import json
import unittest
from pathlib import Path
from unittest.mock import Mock

from requests.exceptions import RequestException
from ytmusicapi.exceptions import YTMusicServerError, YTMusicUserError

from app.errors import (
    ProviderUnavailableError,
    SourceNotFoundError,
    UnsupportedProviderError,
)
from app.generated.resolver_v1 import (
    CataloguePlaylistScope,
    CatalogueVideoType,
    SourceIdentity,
)
from app.youtube.editorial import (
    YouTubeMusicEditorial,
    parse_item_count,
    playlist_id_of,
)

FIXTURES = Path(__file__).parent / "fixtures" / "editorial"


def fixture(name: str):
    with (FIXTURES / name).open(encoding="utf-8") as handle:
        return json.load(handle)


def playlist_source(external_id: str = "RDCLAK5uy_gym") -> SourceIdentity:
    return SourceIdentity(provider_id="youtube_music", external_id=external_id)


class ChartsTest(unittest.TestCase):
    def test_charts_read_videos_genres_and_artists_without_songs(self) -> None:
        client = Mock()
        client.get_charts.return_value = fixture("ytm_charts_us.json")

        charts = YouTubeMusicEditorial(client).charts("US")

        client.get_charts.assert_called_once_with("US")
        self.assertEqual(charts.country, "US")
        self.assertEqual(
            [(p.source.external_id, p.title) for p in charts.playlists],
            [
                (
                    "PL4fGSI1pDJn69On1f-8NAvX_CYlx7QyZc",
                    "Top 100 Music Videos United States",
                )
            ],
        )
        self.assertEqual(
            str(charts.playlists[0].artwork_url), "https://art.test/top-videos.jpg"
        )
        self.assertEqual(
            [p.source.external_id for p in charts.genres],
            ["PL4fGSI1pDJn6sMPCoD7PdSlEgyUylgxuT"],
        )
        self.assertIsNone(charts.genres[0].artwork_url)
        self.assertEqual(
            [(a.source.external_id, a.name) for a in charts.artists],
            [("UCPKWE1H6xhxwPlqUlKgHb_w", "Sabrina Carpenter")],
        )

    def test_charts_without_genres_or_artists_are_empty_lists(self) -> None:
        client = Mock()
        client.get_charts.return_value = {"countries": {}, "videos": []}

        charts = YouTubeMusicEditorial(client).charts("ZZ")

        self.assertEqual(charts.playlists, [])
        self.assertEqual(charts.genres, [])
        self.assertEqual(charts.artists, [])

    def test_charts_that_are_not_a_mapping_are_a_provider_failure(self) -> None:
        client = Mock()
        client.get_charts.return_value = ["not", "charts"]

        with self.assertRaises(ProviderUnavailableError):
            YouTubeMusicEditorial(client).charts("ZZ")


class MoodsTest(unittest.TestCase):
    def test_mood_categories_keep_sections_and_drop_unreadable_rows(self) -> None:
        client = Mock()
        client.get_mood_categories.return_value = fixture("ytm_mood_categories.json")

        moods = YouTubeMusicEditorial(client).mood_categories()

        self.assertEqual(
            [
                (section.title, [category.title for category in section.categories])
                for section in moods.sections
            ],
            [("Moods & moments", ["Workout", "Chill"]), ("Genres", ["Hip-Hop"])],
        )
        self.assertEqual(
            moods.sections[0].categories[0].params, "ggMPOg1uX1JOQWZFeDByc2Jm"
        )

    def test_mood_playlists_normalize_playlist_rows(self) -> None:
        client = Mock()
        client.get_mood_playlists.return_value = [
            {
                "title": "Beast Mode",
                "playlistId": "RDCLAK5uy_beast",
                "thumbnails": [],
                "description": "Playlist • YouTube Music",
            },
            {"title": "No identity"},
        ]

        playlists = YouTubeMusicEditorial(client).mood_playlists("ggMPOg1uX1JOQ")

        client.get_mood_playlists.assert_called_once_with("ggMPOg1uX1JOQ")
        self.assertEqual(
            [p.source.external_id for p in playlists.results], ["RDCLAK5uy_beast"]
        )

    def test_rejected_mood_params_are_not_found(self) -> None:
        for failure in [
            YTMusicUserError("bad params"),
            YTMusicServerError("Server returned HTTP 400: Bad Request.\nInvalid"),
        ]:
            with self.subTest(failure=str(failure)):
                client = Mock()
                client.get_mood_playlists.side_effect = failure

                with self.assertRaises(SourceNotFoundError):
                    YouTubeMusicEditorial(client).mood_playlists("ggMPOg1uX1JOQ")


class PlaylistSearchTest(unittest.TestCase):
    def test_featured_search_strips_the_browse_prefix_when_there_is_no_playlist_id(
        self,
    ) -> None:
        client = Mock()
        client.search.return_value = fixture("ytm_playlist_search_featured.json")

        found = YouTubeMusicEditorial(client).search_playlists(
            "gym", 10, CataloguePlaylistScope.featured
        )

        client.search.assert_called_once_with(
            "gym", filter="featured_playlists", limit=10
        )
        self.assertEqual(
            [
                (p.source.external_id, p.title, p.author, p.item_count)
                for p in found.results
            ],
            [
                (
                    "RDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI",
                    "Gym Music",
                    "YouTube Music",
                    100,
                ),
                ("RDCLAK5uy_workout", "Workout Hits", "YouTube Music", 1250),
            ],
        )

    def test_community_search_uses_the_community_filter_and_caps_results(
        self,
    ) -> None:
        client = Mock()
        client.search.return_value = fixture("ytm_playlist_search_featured.json")

        found = YouTubeMusicEditorial(client).search_playlists(
            "gym", 1, CataloguePlaylistScope.community
        )

        client.search.assert_called_once_with(
            "gym", filter="community_playlists", limit=2
        )
        self.assertEqual(len(found.results), 1)

    def test_community_search_ranks_by_views_and_filters_tiny_playlists(
        self,
    ) -> None:
        client = Mock()
        client.search.return_value = [
            {
                "title": "Low Views Mix",
                "browseId": "VLPL_low_views",
                "author": "user1",
                "thumbnails": [],
            },
            {
                "title": "Tiny Spam Mix",
                "browseId": "VLPL_tiny_spam",
                "author": "spammer",
                "thumbnails": [],
            },
            {
                "title": "Popular Gym Hits",
                "browseId": "VLPL_high_views",
                "author": "curator",
                "thumbnails": [],
            },
        ]
        details = {
            "PL_low_views": {"views": 17, "trackCount": 40},
            "PL_tiny_spam": {"views": 5000, "trackCount": 6},
            "PL_high_views": {"views": 887, "trackCount": 35},
        }
        client.get_playlist.side_effect = lambda pid, limit=1: details[pid]

        found = YouTubeMusicEditorial(client).search_playlists(
            "gym", 5, CataloguePlaylistScope.community
        )

        self.assertEqual(
            [(p.source.external_id, p.title, p.item_count) for p in found.results],
            [
                ("PL_high_views", "Popular Gym Hits", 35),
                ("PL_low_views", "Low Views Mix", 40),
            ],
        )

    def test_search_translates_provider_failures(self) -> None:
        for failure in [
            YTMusicServerError("Server returned HTTP 404: Not Found.\n"),
            YTMusicUserError("invalid filter"),
            RequestException("private transport details"),
            KeyError("layout changed"),
        ]:
            with self.subTest(failure=type(failure).__name__):
                client = Mock()
                client.search.side_effect = failure

                with self.assertRaises(ProviderUnavailableError):
                    YouTubeMusicEditorial(client).search_playlists(
                        "gym", 5, CataloguePlaylistScope.featured
                    )


class PlaylistFetchTest(unittest.TestCase):
    def test_playlist_keeps_atv_and_omv_tracks_and_drops_unplayable_rows(
        self,
    ) -> None:
        client = Mock()
        client.get_playlist.return_value = fixture("ytm_playlist_gym.json")

        playlist = YouTubeMusicEditorial(client).fetch_playlist(
            playlist_source("VLRDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI"), 100
        )

        client.get_playlist.assert_called_once_with(
            "RDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI", limit=100
        )
        self.assertEqual(
            playlist.playlist.source.external_id,
            "RDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI",
        )
        self.assertEqual(playlist.playlist.title, "Gym Music")
        self.assertEqual(playlist.playlist.author, "YouTube Music")
        self.assertEqual(playlist.playlist.item_count, 6)
        self.assertEqual(
            [
                (track.source.external_id, track.video_type)
                for track in playlist.results
            ],
            [
                ("ATVtrack001", CatalogueVideoType.atv),
                ("OMVtrack002", CatalogueVideoType.omv),
            ],
        )

        studio, video = playlist.results
        self.assertEqual(studio.duration_ms, 192000)
        self.assertEqual(str(studio.artwork_url), "https://art.test/studio.jpg")
        self.assertEqual(studio.album.title, "Alligator Bites Never Heal")
        self.assertEqual(studio.album.source.external_id, "MPREb_abnh")
        self.assertIsNone(video.duration_ms)
        self.assertIsNone(video.artwork_url)
        self.assertIsNone(video.album)
        self.assertEqual([artist.name for artist in video.artists], ["Kendrick Lamar", "SZA"])
        self.assertIsNone(video.artists[1].source)

    def test_playlist_tracks_are_capped_at_the_limit(self) -> None:
        client = Mock()
        client.get_playlist.return_value = fixture("ytm_playlist_gym.json")

        playlist = YouTubeMusicEditorial(client).fetch_playlist(playlist_source(), 1)

        self.assertEqual(
            [track.source.external_id for track in playlist.results], ["ATVtrack001"]
        )

    def test_malformed_playlist_ids_are_not_found_without_a_provider_call(
        self,
    ) -> None:
        for external_id in ["VL", "bad id", "../etc", "x" * 129]:
            with self.subTest(external_id=external_id):
                client = Mock()

                with self.assertRaises(SourceNotFoundError):
                    YouTubeMusicEditorial(client).fetch_playlist(
                        playlist_source(external_id), 10
                    )
                client.get_playlist.assert_not_called()

    def test_another_providers_playlist_is_unsupported(self) -> None:
        client = Mock()

        with self.assertRaises(UnsupportedProviderError):
            YouTubeMusicEditorial(client).fetch_playlist(
                SourceIdentity(provider_id="spotify", external_id="37i9dQZF1DX"), 10
            )
        client.get_playlist.assert_not_called()

    def test_missing_playlists_are_not_found(self) -> None:
        for failure in [
            YTMusicUserError("missing"),
            YTMusicServerError("Server returned HTTP 404: Not Found.\nGone"),
        ]:
            with self.subTest(failure=str(failure)):
                client = Mock()
                client.get_playlist.side_effect = failure

                with self.assertRaises(SourceNotFoundError):
                    YouTubeMusicEditorial(client).fetch_playlist(
                        playlist_source(), 10
                    )

    def test_provider_failures_on_a_playlist_are_unavailable(self) -> None:
        for failure in [
            YTMusicServerError("Server returned HTTP 503: Unavailable.\n"),
            RequestException("private transport details"),
            KeyError("layout changed"),
        ]:
            with self.subTest(failure=type(failure).__name__):
                client = Mock()
                client.get_playlist.side_effect = failure

                with self.assertRaises(ProviderUnavailableError):
                    YouTubeMusicEditorial(client).fetch_playlist(
                        playlist_source(), 10
                    )

    def test_a_playlist_without_a_title_is_a_provider_failure(self) -> None:
        client = Mock()
        client.get_playlist.return_value = {"tracks": []}

        with self.assertRaises(ProviderUnavailableError):
            YouTubeMusicEditorial(client).fetch_playlist(playlist_source(), 10)


class ParsingTest(unittest.TestCase):
    def test_playlist_ids_strip_the_browse_prefix(self) -> None:
        self.assertEqual(playlist_id_of("VLRDCLAK5uy_abc"), "RDCLAK5uy_abc")
        self.assertEqual(playlist_id_of("PL4fGSI1pDJn-x"), "PL4fGSI1pDJn-x")
        self.assertIsNone(playlist_id_of(None))
        self.assertIsNone(playlist_id_of("VL"))

    def test_item_counts_read_numbers_and_labels(self) -> None:
        self.assertEqual(parse_item_count(12), 12)
        self.assertEqual(parse_item_count("1,250 songs"), 1250)
        self.assertIsNone(parse_item_count("many"))
        self.assertIsNone(parse_item_count(-1))
        self.assertIsNone(parse_item_count(True))


class WatchRadioTest(unittest.TestCase):
    def test_watch_radio_normalizes_length_thumbnail_album_and_video_type(self) -> None:
        client = Mock()
        client.get_watch_playlist.return_value = fixture("ytm_watch_playlist.json")

        seed = SourceIdentity(provider_id="youtube_music", external_id="ATVseed001")
        response = YouTubeMusicEditorial(client).watch_radio(seed, 25)

        client.get_watch_playlist.assert_called_once_with(
            videoId="ATVseed001", limit=25, radio=True
        )
        self.assertEqual(
            [item.source.external_id for item in response.results],
            ["ATVradio001", "OMVradio002"],
        )

        first = response.results[0]
        self.assertEqual(first.title, "Blue Monday")
        self.assertEqual(first.duration_ms, 449_000)
        self.assertEqual(first.video_type, CatalogueVideoType.atv)
        self.assertIsNotNone(first.album)
        assert first.album is not None
        self.assertEqual(first.album.title, "Power, Corruption & Lies")
        assert first.album.source is not None
        self.assertEqual(first.album.source.external_id, "MPREb_pcl")
        self.assertEqual(
            str(first.artwork_url), "https://lh3.googleusercontent.com/large=w1200-h1200"
        )

        second = response.results[1]
        self.assertEqual(second.duration_ms, 3_735_000)
        self.assertEqual(second.video_type, CatalogueVideoType.omv)
        self.assertEqual(str(second.artwork_url), "https://art.test/omv-thumb.jpg")

    def test_watch_radio_maps_errors_and_missing_tracks(self) -> None:
        seed = SourceIdentity(provider_id="youtube_music", external_id="ATVseed001")

        client = Mock()
        with self.assertRaises(UnsupportedProviderError):
            YouTubeMusicEditorial(client).watch_radio(
                SourceIdentity(provider_id="spotify", external_id="track1"), 10
            )
        client.get_watch_playlist.assert_not_called()

        for failure in [
            YTMusicUserError("removed"),
            YTMusicServerError("Server returned HTTP 404: Not Found"),
        ]:
            with self.subTest(failure=str(failure)):
                client = Mock()
                client.get_watch_playlist.side_effect = failure
                with self.assertRaises(SourceNotFoundError):
                    YouTubeMusicEditorial(client).watch_radio(seed, 10)

        client = Mock()
        client.get_watch_playlist.return_value = {"playlistId": "RDAMVMseed123"}
        with self.assertRaises(SourceNotFoundError):
            YouTubeMusicEditorial(client).watch_radio(seed, 10)

        for failure in [
            YTMusicServerError("Server returned HTTP 503: Unavailable"),
            RequestException("network timeout"),
        ]:
            with self.subTest(failure=type(failure).__name__):
                client = Mock()
                client.get_watch_playlist.side_effect = failure
                with self.assertRaises(ProviderUnavailableError):
                    YouTubeMusicEditorial(client).watch_radio(seed, 10)
