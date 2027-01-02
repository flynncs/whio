mod middleware;
pub(crate) mod native;
pub(crate) mod openapi;
pub(crate) mod routes;
mod web;

use axum::{
    Router,
    routing::{get, post},
};

use crate::http::native::app_logins as facade_accounts;
use crate::{AppState, facades};
use axum::{Extension, middleware::from_fn};
use whio::auth::app_logins::Facade;

struct UnconstructedValidator;

#[async_trait::async_trait]
impl whio::listens::destinations::DestinationValidator for UnconstructedValidator {
    async fn validate(
        &self,
        _provider_id: &whio::listens::destinations::DestinationProvider,
        _token: &str,
    ) -> Result<
        whio::listens::destinations::ValidatedDestination,
        whio::listens::destinations::ValidationError,
    > {
        Err(whio::listens::destinations::ValidationError::Unavailable)
    }
}

pub(crate) fn router(state: AppState) -> Router {
    Router::new()
        .route("/health/live", get(routes::health::live))
        .route("/health/ready", get(routes::health::ready))
        .route("/auth/login", get(native::sessions::login))
        .route("/auth/callback", get(native::sessions::callback))
        .route("/auth/logout", post(native::sessions::logout))
        .route("/api/v1/openapi.json", get(openapi::serve))
        .route("/api/v1/me", get(native::sessions::me))
        .route(
            "/api/v1/me/sessions",
            get(native::sessions::sessions).delete(native::sessions::end_other_sessions),
        )
        .route(
            "/api/v1/me/sessions/{id}",
            axum::routing::delete(native::sessions::end_session),
        )
        .route(
            "/api/v1/me/facade-accounts",
            get(facade_accounts::list).post(facade_accounts::create),
        )
        .route(
            "/api/v1/me/facade-accounts/{id}",
            axum::routing::delete(facade_accounts::revoke),
        )
        .route(
            "/api/v1/me/facade-accounts/{id}/password",
            post(facade_accounts::rotate_password),
        )
        .route("/catalogue/search", post(native::library::search))
        .route(
            "/api/v1/library/tracks",
            get(native::library::library_tracks),
        )
        .route(
            "/api/v1/library/albums",
            get(native::library::library_albums),
        )
        .route("/api/v1/library/albums/{id}", get(native::library::album))
        .route(
            "/api/v1/library/artists",
            get(native::library::library_artists),
        )
        .route("/api/v1/library/artists/{id}", get(native::library::artist))
        .route(
            "/api/v1/playlists",
            get(crate::http::native::playlists::list).post(crate::http::native::playlists::create),
        )
        .route(
            "/api/v1/playlists/discover",
            get(crate::http::native::playlists::discover),
        )
        .route(
            "/api/v1/playlists/generate",
            post(crate::http::native::playlists::generate),
        )
        .route(
            "/api/v1/playlists/{id}",
            get(crate::http::native::playlists::detail)
                .patch(crate::http::native::playlists::update)
                .delete(crate::http::native::playlists::remove),
        )
        .route(
            "/api/v1/playlists/{id}/fork",
            post(crate::http::native::playlists::fork),
        )
        .route(
            "/api/v1/playlists/{id}/refresh",
            post(crate::http::native::playlists::refresh),
        )
        .route(
            "/api/v1/playlists/{id}/subscription",
            axum::routing::put(crate::http::native::playlists::subscribe)
                .delete(crate::http::native::playlists::unsubscribe),
        )
        .route(
            "/api/v1/playlists/{id}/entries/{entry_id}/move",
            post(crate::http::native::playlists::move_entry),
        )
        .route(
            "/api/v1/managed-playlists",
            get(native::managed_playlists::list_managed_playlists)
                .post(native::managed_playlists::create_managed_playlist),
        )
        .route(
            "/api/v1/managed-playlists/{id}",
            get(native::managed_playlists::get_managed_playlist)
                .patch(native::managed_playlists::update_managed_playlist)
                .delete(native::managed_playlists::delete_managed_playlist),
        )
        .route(
            "/api/v1/me/curation-preferences",
            get(native::managed_playlists::get_curation_preferences)
                .put(native::managed_playlists::update_curation_preferences),
        )
        .route(
            "/api/v1/providers/ytm/charts",
            get(native::managed_playlists::browse_ytm_charts),
        )
        .route(
            "/api/v1/providers/ytm/moods",
            get(native::managed_playlists::browse_ytm_moods),
        )
        .route(
            "/api/v1/providers/ytm/playlists/search",
            get(native::managed_playlists::search_ytm_playlists),
        )
        .route(
            "/api/v1/providers/ytm/playlists/{playlist_id}/tracks",
            get(native::managed_playlists::preview_ytm_playlist),
        )
        .route("/api/v1/listens", post(native::listens::submit))
        .route("/api/v1/history", get(native::listens::read))
        .route(
            "/api/v1/activity",
            get(native::listens::activity).post(native::listens::report),
        )
        .route(
            "/api/v1/queue",
            get(native::queue::read)
                .put(native::queue::save)
                .delete(native::queue::clear),
        )
        .route(
            "/playback/tracks/{track_id}/stream",
            get(native::playback::stream),
        )
        .route(
            "/playback/tracks/{track_id}/hls/playlist.m3u8",
            get(native::hls::playlist),
        )
        .route(
            "/playback/tracks/{track_id}/hls/init.mp4",
            get(native::hls::init),
        )
        .route(
            "/playback/tracks/{track_id}/hls/segment/{index}",
            get(native::hls::segment),
        )
        .route(
            "/playback/tracks/{track_id}/artwork",
            get(native::library::artwork),
        )
        .nest(
            "/rest",
            facades::subsonic::router().layer(Extension(Facade::Subsonic)),
        )
        .nest(
            "/compat/subsonic/rest",
            facades::subsonic::router()
                .layer(Extension(Facade::Subsonic))
                .layer(from_fn(facades::cors)),
        )
        // the navidrome client reaches its Subsonic surface here, with the
        // navidrome-bound account it signed in with
        .nest(
            "/compat/navidrome/rest",
            facades::subsonic::router()
                .layer(Extension(Facade::Navidrome))
                .layer(from_fn(facades::cors)),
        )
        .nest(
            "/compat/navidrome",
            facades::navidrome::router::<AppState>().layer(from_fn(facades::cors)),
        )
        .merge(crate::http::native::playlist_admin::routes().with_state(
            crate::http::native::playlist_admin::AdminState {
                playlists: std::sync::Arc::clone(&state.playlists),
                credential: state.access(),
            },
        ))
        .merge(crate::http::native::acquisition::routes().with_state(
            crate::http::native::acquisition::AcquisitionState {
                service: state.acquisition(),
                credential: state.access(),
            },
        ))
        .merge(crate::http::native::artist_info::routes().with_state(
            crate::http::native::artist_info::ArtistInfoState::with_defaults(
                std::sync::Arc::clone(&state.library),
                state.access(),
                state.metadata_profile().clone(),
                state.metadata_language().to_owned(),
                state.discovery_service(),
                state.metadata_service(),
            ),
        ))
        .merge(native::listens::delivery_routes().with_state(
            native::listens::ListenDeliveryState {
                delivery: state.delivery(),
                credential: state.access(),
            },
        ))
        .merge(crate::http::native::destinations::routes().with_state(
            crate::http::native::destinations::DestinationState::new(
                state.destinations().unwrap_or_else(|| {
                    std::sync::Arc::new(whio::listens::destinations::disabled(std::sync::Arc::new(
                        UnconstructedValidator,
                    )))
                }),
                state.access(),
            ),
        ))
        .fallback(web::fallback)
        .layer(axum::middleware::from_fn_with_state(
            std::sync::Arc::clone(&state.client_ip_policy),
            middleware::request_id,
        ))
        .with_state(state)
}
