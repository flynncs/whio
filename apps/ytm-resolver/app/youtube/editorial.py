"""YouTube Music's editorial surfaces: charts, moods and genres, playlist search
and playlist tracks.

Every row the provider returns is untrusted. A row that cannot be read into the
contract is dropped rather than failing the whole response, and each list is
capped at the contract's bound.
"""

from collections.abc import Callable, Iterable, Mapping
from concurrent.futures import ThreadPoolExecutor
from typing import Any, TypeVar

from requests.exceptions import RequestException
from ytmusicapi import YTMusic
from ytmusicapi.exceptions import YTMusicServerError, YTMusicUserError

from app.errors import (
    ProviderUnavailableError,
    SourceNotFoundError,
    UnsupportedProviderError,
)
from app.generated.resolver_v1 import (
    CatalogueArtist,
    CatalogueArtistCandidate,
    CatalogueCandidate,
    CatalogueCandidatesResponse,
    CatalogueChartsResponse,
    CatalogueMoodCategoriesResponse,
    CatalogueMoodCategory,
    CatalogueMoodSection,
    CataloguePlaylistCandidate,
    CataloguePlaylistScope,
    CataloguePlaylistsResponse,
    CataloguePlaylistTracksResponse,
    CatalogueVideoType,
    SourceIdentity,
)
from app.youtube.catalogue import (
    normalize_artist_result,
    parse_album,
    parse_artwork_url,
    parse_count,
    parse_duration_ms,
    parse_duration_seconds,
    parse_source,
)

PROVIDER_ID = "youtube_music"
BROWSE_PLAYLIST_PREFIX = "VL"
MAX_PLAYLIST_ID_LENGTH = 128
MAX_TEXT_LENGTH = 500
MAX_LABEL_LENGTH = 200
MAX_PARAMS_LENGTH = 512

MAX_CHART_PLAYLISTS = 50
MAX_CHART_GENRES = 100
MAX_CHART_ARTISTS = 100
MAX_MOOD_SECTIONS = 50
MAX_MOOD_CATEGORIES = 200
MAX_PLAYLISTS = 100

_MIN_COMMUNITY_TRACKS = 10
_COMMUNITY_ENRICH_CAP = 8
_COMMUNITY_FETCH_CAP = 12
_COMMUNITY_ENRICH_WORKERS = 4

SEARCH_FILTERS: Mapping[CataloguePlaylistScope, str] = {
    CataloguePlaylistScope.featured: "featured_playlists",
    CataloguePlaylistScope.community: "community_playlists",
}

# Only studio audio and official music videos are playable tracks. User
# uploads, podcast episodes and rows with no type at all are dropped.
VIDEO_TYPES: Mapping[str, CatalogueVideoType] = {
    "MUSIC_VIDEO_TYPE_ATV": CatalogueVideoType.atv,
    "MUSIC_VIDEO_TYPE_OMV": CatalogueVideoType.omv,
}

# ytmusicapi reports a layout it cannot read as a lookup error.
SHAPE_ERRORS = (KeyError, IndexError, TypeError)

T = TypeVar("T")


class YouTubeMusicEditorial:
    _client: YTMusic

    def __init__(self, client: YTMusic) -> None:
        self._client = client

    def charts(self, country: str) -> CatalogueChartsResponse:
        charts = _call(lambda: self._client.get_charts(country))
        if not isinstance(charts, Mapping):
            raise ProviderUnavailableError("The provider returned invalid charts")
        return CatalogueChartsResponse(
            country=country,
            playlists=_collect(
                charts.get("videos"), normalize_playlist, MAX_CHART_PLAYLISTS
            ),
            genres=_collect(charts.get("genres"), normalize_playlist, MAX_CHART_GENRES),
            artists=_collect(
                charts.get("artists"), normalize_chart_artist, MAX_CHART_ARTISTS
            ),
        )

    def mood_categories(self) -> CatalogueMoodCategoriesResponse:
        sections = _call(self._client.get_mood_categories)
        if not isinstance(sections, Mapping):
            raise ProviderUnavailableError(
                "The provider returned invalid mood categories"
            )
        return CatalogueMoodCategoriesResponse(
            sections=_collect(
                sections.items(), normalize_mood_section, MAX_MOOD_SECTIONS
            )
        )

    def mood_playlists(self, params: str) -> CataloguePlaylistsResponse:
        playlists = _call(
            lambda: self._client.get_mood_playlists(params), addressed=True
        )
        return CataloguePlaylistsResponse(
            results=_collect(playlists, normalize_playlist, MAX_PLAYLISTS)
        )

    def search_playlists(
        self, query: str, limit: int, scope: CataloguePlaylistScope
    ) -> CataloguePlaylistsResponse:
        if scope != CataloguePlaylistScope.community:
            results = _call(
                lambda: self._client.search(
                    query, filter=SEARCH_FILTERS[scope], limit=limit
                )
            )
            return CataloguePlaylistsResponse(
                results=_collect(results, normalize_playlist, limit)
            )

        fetch_limit = min(max(limit * 2, limit), _COMMUNITY_FETCH_CAP)
        results = _call(
            lambda: self._client.search(
                query, filter=SEARCH_FILTERS[scope], limit=fetch_limit
            )
        )
        candidates = _collect(results, normalize_playlist, fetch_limit)
        if not candidates or limit <= 0:
            return CataloguePlaylistsResponse(results=[])

        def enrich_one(
            candidate: CataloguePlaylistCandidate,
        ) -> tuple[CataloguePlaylistCandidate, int | None, int | None]:
            try:
                detail = self._client.get_playlist(
                    candidate.source.external_id, limit=1
                )
            except Exception:
                return candidate, None, candidate.item_count
            if not isinstance(detail, Mapping):
                return candidate, None, candidate.item_count
            views = _parse_int(detail.get("views"))
            track_count = _parse_int(detail.get("trackCount"))
            if track_count is not None:
                candidate = candidate.model_copy(update={"item_count": track_count})
            return candidate, views, track_count if track_count is not None else candidate.item_count

        to_enrich = candidates[:_COMMUNITY_ENRICH_CAP]
        with ThreadPoolExecutor(max_workers=_COMMUNITY_ENRICH_WORKERS) as pool:
            enriched_head = list(pool.map(enrich_one, to_enrich))

        enriched: list[tuple[CataloguePlaylistCandidate, int | None, int | None, int]] = [
            (cand, views, track_count, idx)
            for idx, (cand, views, track_count) in enumerate(enriched_head)
        ]
        for idx, cand in enumerate(
            candidates[_COMMUNITY_ENRICH_CAP:], start=len(enriched_head)
        ):
            enriched.append((cand, None, cand.item_count, idx))

        non_spam = [
            entry
            for entry in enriched
            if entry[2] is None or entry[2] >= _MIN_COMMUNITY_TRACKS
        ]
        ranked = non_spam if non_spam else enriched
        ranked.sort(
            key=lambda entry: (
                entry[1] if entry[1] is not None else -1,
                entry[2] if entry[2] is not None else -1,
                -entry[3],
            ),
            reverse=True,
        )
        return CataloguePlaylistsResponse(
            results=[entry[0] for entry in ranked[:limit]]
        )

    def fetch_playlist(
        self, source: SourceIdentity, limit: int
    ) -> CataloguePlaylistTracksResponse:
        if source.provider_id != PROVIDER_ID:
            raise UnsupportedProviderError(source.provider_id)
        playlist_id = playlist_id_of(source.external_id)
        if playlist_id is None:
            raise SourceNotFoundError("The source is unavailable")
        playlist = _call(
            lambda: self._client.get_playlist(playlist_id, limit=limit),
            addressed=True,
        )
        if not isinstance(playlist, Mapping):
            raise ProviderUnavailableError("The provider returned an invalid playlist")
        title = _text(playlist.get("title"), MAX_TEXT_LENGTH)
        if title is None:
            raise ProviderUnavailableError("The provider returned an invalid playlist")
        tracks = playlist.get("tracks")
        return CataloguePlaylistTracksResponse(
            playlist=CataloguePlaylistCandidate(
                source=SourceIdentity(provider_id=PROVIDER_ID, external_id=playlist_id),
                title=title,
                author=parse_author(playlist.get("author")),
                item_count=parse_item_count(playlist.get("trackCount")),
                artwork_url=parse_artwork_url(playlist.get("thumbnails")),
            ),
            results=_collect(
                tracks[:limit] if isinstance(tracks, list) else [],
                normalize_playlist_track,
                limit,
            ),
        )

    def watch_radio(
        self, source: SourceIdentity, limit: int
    ) -> CatalogueCandidatesResponse:
        if source.provider_id != PROVIDER_ID:
            raise UnsupportedProviderError(
                f"Unsupported provider {source.provider_id}"
            )
        video_id = source.external_id.strip()
        if not video_id or len(video_id) > 512:
            raise SourceNotFoundError("The watch-radio seed was not found")

        payload = _call(
            lambda: self._client.get_watch_playlist(
                videoId=video_id, limit=limit, radio=True
            ),
            addressed=True,
        )
        if not isinstance(payload, Mapping):
            raise ProviderUnavailableError(
                "The provider returned an invalid watch playlist"
            )
        tracks = payload.get("tracks")
        if tracks is None:
            raise SourceNotFoundError("The watch-radio seed has no tracks")
        if not isinstance(tracks, list):
            raise ProviderUnavailableError(
                "The provider returned invalid watch-radio tracks"
            )

        return CatalogueCandidatesResponse(
            results=_collect(tracks[:limit], normalize_watch_radio_track, limit)
        )


def _call(request: Callable[[], T], *, addressed: bool = False) -> T:
    """Calls the provider, mapping its failures to resolver errors. When the
    request names one source, the provider rejecting it means that source is
    not there; otherwise it is the provider failing."""
    try:
        return request()
    except YTMusicUserError as error:
        if addressed:
            raise SourceNotFoundError("The source is unavailable") from error
        raise ProviderUnavailableError(
            "The provider is temporarily unavailable"
        ) from error
    except YTMusicServerError as error:
        if addressed and any(f"HTTP {status}" in str(error) for status in (400, 404)):
            raise SourceNotFoundError("The source is unavailable") from error
        raise ProviderUnavailableError(
            "The provider is temporarily unavailable"
        ) from error
    except (RequestException, *SHAPE_ERRORS) as error:
        raise ProviderUnavailableError(
            "The provider is temporarily unavailable"
        ) from error


def _collect(
    rows: Any, normalize: Callable[[Any], T | None], limit: int
) -> list[T]:
    if not isinstance(rows, Iterable) or isinstance(rows, (str, bytes, Mapping)):
        return []
    collected: list[T] = []
    for row in rows:
        if len(collected) == limit:
            break
        if (candidate := normalize(row)) is not None:
            collected.append(candidate)
    return collected


def normalize_playlist(row: Any) -> CataloguePlaylistCandidate | None:
    if not isinstance(row, Mapping):
        return None
    playlist_id = playlist_id_of(row.get("playlistId")) or playlist_id_of(
        row.get("browseId")
    )
    title = _text(row.get("title"), MAX_TEXT_LENGTH)
    if playlist_id is None or title is None:
        return None
    return CataloguePlaylistCandidate(
        source=SourceIdentity(provider_id=PROVIDER_ID, external_id=playlist_id),
        title=title,
        author=parse_author(row.get("author")),
        item_count=parse_item_count(row.get("itemCount") or row.get("count")),
        artwork_url=parse_artwork_url(row.get("thumbnails")),
    )


def normalize_chart_artist(row: Any) -> CatalogueArtistCandidate | None:
    if not isinstance(row, Mapping):
        return None
    return normalize_artist_result({**row, "name": row.get("title")})


def normalize_mood_section(entry: Any) -> CatalogueMoodSection | None:
    if not isinstance(entry, tuple) or len(entry) != 2:
        return None
    title, categories = entry
    title = _text(title, MAX_LABEL_LENGTH)
    if title is None:
        return None
    return CatalogueMoodSection(
        title=title,
        categories=_collect(categories, normalize_mood_category, MAX_MOOD_CATEGORIES),
    )


def normalize_mood_category(row: Any) -> CatalogueMoodCategory | None:
    if not isinstance(row, Mapping):
        return None
    title = _text(row.get("title"), MAX_LABEL_LENGTH)
    params = row.get("params")
    if (
        title is None
        or not isinstance(params, str)
        or not params
        or len(params) > MAX_PARAMS_LENGTH
    ):
        return None
    return CatalogueMoodCategory(title=title, params=params)


def normalize_playlist_track(row: Any) -> CatalogueCandidate | None:
    if not isinstance(row, Mapping):
        return None
    return _normalize_track_candidate(
        row,
        duration_ms=parse_duration_seconds(row.get("duration_seconds")),
        artwork_url=parse_artwork_url(row.get("thumbnails")),
    )


def normalize_watch_radio_track(row: Any) -> CatalogueCandidate | None:
    if not isinstance(row, Mapping):
        return None
    raw_length = row.get("length")
    duration_ms = parse_duration_ms(raw_length) if isinstance(raw_length, str) else None
    if duration_ms is not None and duration_ms < 0:
        duration_ms = None
    if duration_ms is None:
        duration_ms = parse_duration_seconds(row.get("duration_seconds"))
    thumbnails = row.get("thumbnail")
    if thumbnails is None:
        thumbnails = row.get("thumbnails")
    return _normalize_track_candidate(
        row,
        duration_ms=duration_ms,
        artwork_url=parse_artwork_url(thumbnails),
    )


def _normalize_track_candidate(
    row: Mapping[str, Any], *, duration_ms: int | None, artwork_url: str | None
) -> CatalogueCandidate | None:
    if row.get("isAvailable") is False:
        return None
    video_type = VIDEO_TYPES.get(row.get("videoType"))  # type: ignore[arg-type]
    video_id = row.get("videoId")
    title = _text(row.get("title"), MAX_TEXT_LENGTH)
    if (
        video_type is None
        or not isinstance(video_id, str)
        or not video_id
        or len(video_id) > 512
        or title is None
    ):
        return None
    artists = _collect(row.get("artists"), normalize_track_artist, 50)
    if not artists:
        return None
    return CatalogueCandidate(
        source=SourceIdentity(provider_id=PROVIDER_ID, external_id=video_id),
        title=title,
        artists=artists,
        duration_ms=duration_ms,
        album=parse_album(row.get("album")),
        artwork_url=artwork_url,
        video_type=video_type,
    )


def normalize_track_artist(row: Any) -> CatalogueArtist | None:
    if not isinstance(row, Mapping):
        return None
    name = _text(row.get("name"), MAX_TEXT_LENGTH)
    if name is None:
        return None
    return CatalogueArtist(name=name, source=parse_source(row.get("id")))


def playlist_id_of(value: Any) -> str | None:
    """A playlist id as the provider addresses it for playback: the browse
    form's `VL` prefix is stripped."""
    if not isinstance(value, str):
        return None
    if value.startswith(BROWSE_PLAYLIST_PREFIX):
        value = value[len(BROWSE_PLAYLIST_PREFIX) :]
    if (
        not value
        or len(value) > MAX_PLAYLIST_ID_LENGTH
        or not all(
            character.isascii() and (character.isalnum() or character in "_-")
            for character in value
        )
    ):
        return None
    return value


def parse_author(value: Any) -> str | None:
    if isinstance(value, Mapping):
        value = value.get("name")
    elif isinstance(value, list):
        names = [
            name
            for author in value
            if isinstance(author, Mapping)
            and (name := _text(author.get("name"), MAX_TEXT_LENGTH))
        ]
        value = ", ".join(names)
    return _text(value, MAX_TEXT_LENGTH)


def parse_item_count(value: Any) -> int | None:
    if isinstance(value, str):
        digits = value.split(" ")[0].replace(",", "")
        return int(digits) if digits.isdigit() else None
    return parse_count(value)


def _parse_int(value: Any) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value if value >= 0 else None
    if isinstance(value, str):
        digits = value.strip().replace(",", "")
        return int(digits) if digits.isdigit() else None
    return None


def _text(value: Any, max_length: int) -> str | None:
    if not isinstance(value, str):
        return None
    value = value.strip()
    return value if value and len(value) <= max_length else None
