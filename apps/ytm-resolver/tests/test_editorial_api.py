import unittest
from unittest.mock import Mock

from fastapi.testclient import TestClient

from app.api.editorial import get_editorial
from app.errors import (
    ProviderUnavailableError,
    SourceNotFoundError,
    UnsupportedProviderError,
)
from app.generated.resolver_v1 import (
    CatalogueArtist,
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
from app.main import app
from app.youtube.editorial import YouTubeMusicEditorial


def source(external_id: str) -> SourceIdentity:
    return SourceIdentity(provider_id="youtube_music", external_id=external_id)


def gym() -> CataloguePlaylistCandidate:
    return CataloguePlaylistCandidate(source=source("RDCLAK5uy_gym"), title="Gym Music")


class EditorialRoutesTest(unittest.TestCase):
    def setUp(self) -> None:
        self.editorial = Mock(spec=YouTubeMusicEditorial)
        app.dependency_overrides[get_editorial] = lambda: self.editorial
        self.client = TestClient(app)

    def tearDown(self) -> None:
        app.dependency_overrides.clear()

    def test_capabilities_advertise_the_editorial_operations(self) -> None:
        response = self.client.get("/v1/capabilities")

        self.assertEqual(response.status_code, 200)
        self.assertTrue(
            {
                "catalogue.charts",
                "catalogue.mood-categories",
                "catalogue.mood-playlists",
                "catalogue.playlist-search",
                "catalogue.playlist",
                "catalogue.watch-radio",
            }.issubset(set(response.json()["providers"][0]["capabilities"]))
        )

    def test_charts_match_the_contract(self) -> None:
        self.editorial.charts.return_value = CatalogueChartsResponse(
            country="NZ", playlists=[gym()]
        )

        response = self.client.post("/v1/catalogue/charts", json={"country": "NZ"})

        self.assertEqual(response.status_code, 200)
        self.editorial.charts.assert_called_once_with("NZ")
        self.assertEqual(
            response.json(),
            {
                "country": "NZ",
                "playlists": [
                    {
                        "source": {
                            "provider_id": "youtube_music",
                            "external_id": "RDCLAK5uy_gym",
                        },
                        "title": "Gym Music",
                    }
                ],
                "genres": [],
                "artists": [],
            },
        )

    def test_charts_reject_a_country_that_is_not_a_code(self) -> None:
        for country in ["nz", "NZL", "", "Z1"]:
            with self.subTest(country=country):
                response = self.client.post(
                    "/v1/catalogue/charts", json={"country": country}
                )

                self.assertEqual(response.status_code, 400)
        self.editorial.charts.assert_not_called()

    def test_mood_categories_match_the_contract(self) -> None:
        self.editorial.mood_categories.return_value = CatalogueMoodCategoriesResponse(
            sections=[
                CatalogueMoodSection(
                    title="Moods & moments",
                    categories=[CatalogueMoodCategory(title="Workout", params="ggMP")],
                )
            ]
        )

        response = self.client.get("/v1/catalogue/mood-categories")

        self.assertEqual(response.status_code, 200)
        self.assertEqual(
            response.json(),
            {
                "sections": [
                    {
                        "title": "Moods & moments",
                        "categories": [{"title": "Workout", "params": "ggMP"}],
                    }
                ]
            },
        )

    def test_mood_playlists_pass_the_params_and_map_not_found(self) -> None:
        self.editorial.mood_playlists.side_effect = SourceNotFoundError("private")

        response = self.client.post(
            "/v1/catalogue/mood-playlists", json={"params": "ggMP"}
        )

        self.assertEqual(response.status_code, 404)
        self.assertEqual(response.json()["code"], "source_not_found")
        self.assertNotIn("private", response.text)
        self.editorial.mood_playlists.assert_called_once_with("ggMP")

    def test_playlist_search_passes_scope_and_validates_limits(self) -> None:
        self.editorial.search_playlists.return_value = CataloguePlaylistsResponse(
            results=[gym()]
        )

        response = self.client.post(
            "/v1/catalogue/playlist-search",
            json={"query": "gym", "limit": 5, "scope": "community"},
        )

        self.assertEqual(response.status_code, 200)
        self.editorial.search_playlists.assert_called_once_with(
            "gym", 5, CataloguePlaylistScope.community
        )
        for body in [
            {"query": "gym", "limit": 26, "scope": "featured"},
            {"query": "", "limit": 5, "scope": "featured"},
            {"query": "gym", "limit": 5, "scope": "everything"},
            {"query": "gym", "limit": 5},
        ]:
            with self.subTest(body=body):
                rejected = self.client.post("/v1/catalogue/playlist-search", json=body)

                self.assertEqual(rejected.status_code, 400)

    def test_playlist_search_provider_failure_matches_the_contract(self) -> None:
        self.editorial.search_playlists.side_effect = ProviderUnavailableError(
            "private provider details"
        )

        response = self.client.post(
            "/v1/catalogue/playlist-search",
            headers={"X-Request-ID": "request-789"},
            json={"query": "gym", "limit": 5, "scope": "featured"},
        )

        self.assertEqual(response.status_code, 503)
        self.assertEqual(
            response.json(),
            {
                "code": "provider_unavailable",
                "message": "The provider is temporarily unavailable",
                "request_id": "request-789",
            },
        )

    def test_playlist_fetch_matches_the_contract(self) -> None:
        self.editorial.fetch_playlist.return_value = CataloguePlaylistTracksResponse(
            playlist=gym(),
            results=[
                CatalogueCandidate(
                    source=source("ATVtrack001"),
                    title="Studio Track",
                    artists=[CatalogueArtist(name="Doechii")],
                    duration_ms=192000,
                    video_type=CatalogueVideoType.atv,
                )
            ],
        )

        response = self.client.post(
            "/v1/catalogue/playlist",
            json={
                "source": {
                    "provider_id": "youtube_music",
                    "external_id": "RDCLAK5uy_gym",
                },
                "limit": 100,
            },
        )

        self.assertEqual(response.status_code, 200)
        self.editorial.fetch_playlist.assert_called_once_with(
            source("RDCLAK5uy_gym"), 100
        )
        track = response.json()["results"][0]
        self.assertEqual(track["video_type"], "atv")
        self.assertEqual(track["duration_ms"], 192000)
        self.assertEqual(response.json()["playlist"]["title"], "Gym Music")

    def test_playlist_fetch_validates_the_limit(self) -> None:
        for limit in [0, 501]:
            with self.subTest(limit=limit):
                response = self.client.post(
                    "/v1/catalogue/playlist",
                    json={"source": source("RDCLAK5uy_gym").model_dump(), "limit": limit},
                )

                self.assertEqual(response.status_code, 400)
        self.editorial.fetch_playlist.assert_not_called()

    def test_playlist_fetch_maps_resolver_errors(self) -> None:
        for error, status in [
            (SourceNotFoundError("private"), 404),
            (UnsupportedProviderError("private"), 422),
            (ProviderUnavailableError("private"), 503),
        ]:
            with self.subTest(status=status):
                self.editorial.fetch_playlist.side_effect = error

                response = self.client.post(
                    "/v1/catalogue/playlist",
                    json={"source": source("RDCLAK5uy_gym").model_dump(), "limit": 10},
                )

                self.assertEqual(response.status_code, status)
                self.assertNotIn("private", response.text)

    def test_watch_radio_matches_the_contract(self) -> None:
        self.editorial.watch_radio.return_value = CatalogueCandidatesResponse(
            results=[
                CatalogueCandidate(
                    source=source("ATVradio001"),
                    title="Radio Hit",
                    artists=[CatalogueArtist(name="New Order")],
                    duration_ms=210000,
                    video_type=CatalogueVideoType.atv,
                )
            ]
        )

        response = self.client.post(
            "/v1/catalogue/watch-radio",
            json={"source": source("ATVseed001").model_dump(), "limit": 25},
        )

        self.assertEqual(response.status_code, 200)
        self.editorial.watch_radio.assert_called_once_with(source("ATVseed001"), 25)
        self.assertEqual(
            response.json()["results"][0]["source"]["external_id"], "ATVradio001"
        )
        self.assertEqual(response.json()["results"][0]["video_type"], "atv")

    def test_watch_radio_validates_limit_and_maps_errors(self) -> None:
        for limit in [0, 51]:
            with self.subTest(limit=limit):
                response = self.client.post(
                    "/v1/catalogue/watch-radio",
                    json={"source": source("ATVseed001").model_dump(), "limit": limit},
                )
                self.assertEqual(response.status_code, 400)
        self.editorial.watch_radio.assert_not_called()

        for error, status in [
            (SourceNotFoundError("gone"), 404),
            (UnsupportedProviderError("bad"), 422),
            (ProviderUnavailableError("down"), 503),
        ]:
            with self.subTest(status=status):
                self.editorial.watch_radio.side_effect = error
                response = self.client.post(
                    "/v1/catalogue/watch-radio",
                    json={"source": source("ATVseed001").model_dump(), "limit": 10},
                )
                self.assertEqual(response.status_code, status)
