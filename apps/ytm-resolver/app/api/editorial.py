from typing import Annotated

from fastapi import APIRouter, Depends
from ytmusicapi import YTMusic

from app.generated.resolver_v1 import (
    CapabilityId,
    CatalogueChartsRequest,
    CatalogueChartsResponse,
    CatalogueMoodCategoriesResponse,
    CatalogueMoodPlaylistsRequest,
    CataloguePlaylistRequest,
    CataloguePlaylistSearchRequest,
    CataloguePlaylistsResponse,
    CataloguePlaylistTracksResponse,
)
from app.youtube.editorial import YouTubeMusicEditorial

EDITORIAL_CAPABILITIES: tuple[CapabilityId, ...] = (
    CapabilityId("catalogue.charts"),
    CapabilityId("catalogue.mood-categories"),
    CapabilityId("catalogue.mood-playlists"),
    CapabilityId("catalogue.playlist-search"),
    CapabilityId("catalogue.playlist"),
)

editorial_router = APIRouter(prefix="/v1/catalogue")


def get_editorial() -> YouTubeMusicEditorial:
    return YouTubeMusicEditorial(YTMusic())


Editorial = Annotated[YouTubeMusicEditorial, Depends(get_editorial)]


@editorial_router.post(
    "/charts",
    response_model=CatalogueChartsResponse,
    response_model_exclude_none=True,
)
def fetch_catalogue_charts(
    request: CatalogueChartsRequest, editorial: Editorial
) -> CatalogueChartsResponse:
    return editorial.charts(request.country)


@editorial_router.get(
    "/mood-categories",
    response_model=CatalogueMoodCategoriesResponse,
    response_model_exclude_none=True,
)
def fetch_catalogue_mood_categories(
    editorial: Editorial,
) -> CatalogueMoodCategoriesResponse:
    return editorial.mood_categories()


@editorial_router.post(
    "/mood-playlists",
    response_model=CataloguePlaylistsResponse,
    response_model_exclude_none=True,
)
def fetch_catalogue_mood_playlists(
    request: CatalogueMoodPlaylistsRequest, editorial: Editorial
) -> CataloguePlaylistsResponse:
    return editorial.mood_playlists(request.params)


@editorial_router.post(
    "/playlist-search",
    response_model=CataloguePlaylistsResponse,
    response_model_exclude_none=True,
)
def search_catalogue_playlists(
    request: CataloguePlaylistSearchRequest, editorial: Editorial
) -> CataloguePlaylistsResponse:
    return editorial.search_playlists(request.query, request.limit, request.scope)


@editorial_router.post(
    "/playlist",
    response_model=CataloguePlaylistTracksResponse,
    response_model_exclude_none=True,
)
def fetch_catalogue_playlist(
    request: CataloguePlaylistRequest, editorial: Editorial
) -> CataloguePlaylistTracksResponse:
    return editorial.fetch_playlist(request.source, request.limit)
