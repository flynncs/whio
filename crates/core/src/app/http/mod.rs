mod middleware;
pub(crate) mod native;
pub(crate) mod openapi;
pub(crate) mod routes;

use axum::{
    Router,
    routing::{get, post},
};

use crate::app::http::native::app_logins as facade_accounts;
use crate::features::auth::app_logins::Facade;
use crate::{app::AppState, facades};
use axum::{Extension, middleware::from_fn};

struct UnconstructedValidator;

#[async_trait::async_trait]
impl crate::features::listens::destinations::DestinationValidator for UnconstructedValidator {
    async fn validate(
        &self,
        _provider_id: &crate::features::listens::destinations::DestinationProvider,
        _token: &str,
    ) -> Result<
        crate::features::listens::destinations::ValidatedDestination,
        crate::features::listens::destinations::ValidationError,
    > {
        Err(crate::features::listens::destinations::ValidationError::Unavailable)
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
        .route(
            "/api/v1/library/artists",
            get(native::library::library_artists),
        )
        .route(
            "/api/v1/playlists",
            get(crate::app::http::native::playlists::list)
                .post(crate::app::http::native::playlists::create),
        )
        .route(
            "/api/v1/playlists/discover",
            get(crate::app::http::native::playlists::discover),
        )
        .route(
            "/api/v1/playlists/generate",
            post(crate::app::http::native::playlists::generate),
        )
        .route(
            "/api/v1/playlists/{id}",
            get(crate::app::http::native::playlists::detail)
                .patch(crate::app::http::native::playlists::update)
                .delete(crate::app::http::native::playlists::remove),
        )
        .route(
            "/api/v1/playlists/{id}/fork",
            post(crate::app::http::native::playlists::fork),
        )
        .route(
            "/api/v1/playlists/{id}/refresh",
            post(crate::app::http::native::playlists::refresh),
        )
        .route(
            "/api/v1/playlists/{id}/subscription",
            axum::routing::put(crate::app::http::native::playlists::subscribe)
                .delete(crate::app::http::native::playlists::unsubscribe),
        )
        .route(
            "/api/v1/playlists/{id}/entries/{entry_id}/move",
            post(crate::app::http::native::playlists::move_entry),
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
        .merge(
            crate::app::http::native::playlist_admin::routes().with_state(
                crate::app::http::native::playlist_admin::AdminState {
                    playlists: std::sync::Arc::clone(&state.playlists),
                    credential: state.access(),
                },
            ),
        )
        .merge(crate::app::http::native::acquisition::routes().with_state(
            crate::app::http::native::acquisition::AcquisitionState {
                service: state.acquisition(),
                credential: state.access(),
            },
        ))
        .merge(crate::app::http::native::artist_info::routes().with_state(
            crate::app::http::native::artist_info::ArtistInfoState::with_defaults(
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
        .merge(crate::app::http::native::destinations::routes().with_state(
            crate::app::http::native::destinations::DestinationState::new(
                state.destinations().unwrap_or_else(|| {
                    std::sync::Arc::new(crate::features::listens::destinations::disabled(
                        std::sync::Arc::new(UnconstructedValidator),
                    ))
                }),
                state.access(),
            ),
        ))
        .fallback(routes::not_found)
        .layer(axum::middleware::from_fn_with_state(
            std::sync::Arc::clone(&state.client_ip_policy),
            middleware::request_id,
        ))
        .with_state(state)
}
