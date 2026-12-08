mod middleware;
pub(crate) mod openapi;
pub(crate) mod routes;

use axum::{
    Router,
    routing::{get, post},
};

use crate::features::auth::app_logins::Facade;
use crate::features::auth::app_logins::api::http as facade_accounts;
use crate::{
    app::AppState,
    facades,
    features::{auth::sessions, listens, music_library, playback, queue},
};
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
        .route("/auth/login", get(sessions::api::login))
        .route("/auth/callback", get(sessions::api::callback))
        .route("/auth/logout", post(sessions::api::logout))
        .route("/api/v1/openapi.json", get(openapi::serve))
        .route("/api/v1/me", get(sessions::api::me))
        .route(
            "/api/v1/me/sessions",
            get(sessions::api::sessions).delete(sessions::api::end_other_sessions),
        )
        .route(
            "/api/v1/me/sessions/{id}",
            axum::routing::delete(sessions::api::end_session),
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
        .route(
            "/catalogue/search",
            post(music_library::api::native::search),
        )
        .route(
            "/api/v1/library/tracks",
            get(music_library::api::native::library_tracks),
        )
        .route(
            "/api/v1/library/albums",
            get(music_library::api::native::library_albums),
        )
        .route(
            "/api/v1/library/artists",
            get(music_library::api::native::library_artists),
        )
        .route(
            "/api/v1/playlists",
            get(crate::features::playlists::api::list)
                .post(crate::features::playlists::api::create),
        )
        .route(
            "/api/v1/playlists/discover",
            get(crate::features::playlists::api::discover),
        )
        .route(
            "/api/v1/playlists/generate",
            post(crate::features::playlists::api::generate),
        )
        .route(
            "/api/v1/playlists/{id}",
            get(crate::features::playlists::api::detail)
                .patch(crate::features::playlists::api::update)
                .delete(crate::features::playlists::api::remove),
        )
        .route(
            "/api/v1/playlists/{id}/fork",
            post(crate::features::playlists::api::fork),
        )
        .route(
            "/api/v1/playlists/{id}/refresh",
            post(crate::features::playlists::api::refresh),
        )
        .route(
            "/api/v1/playlists/{id}/subscription",
            axum::routing::put(crate::features::playlists::api::subscribe)
                .delete(crate::features::playlists::api::unsubscribe),
        )
        .route(
            "/api/v1/playlists/{id}/entries/{entry_id}/move",
            post(crate::features::playlists::api::move_entry),
        )
        .route("/api/v1/listens", post(listens::api::submit))
        .route("/api/v1/history", get(listens::api::read))
        .route(
            "/api/v1/activity",
            get(listens::api::activity).post(listens::api::report),
        )
        .route(
            "/api/v1/queue",
            get(queue::api::read)
                .put(queue::api::save)
                .delete(queue::api::clear),
        )
        .route(
            "/playback/tracks/{track_id}/stream",
            get(playback::api::native::stream),
        )
        .route(
            "/playback/tracks/{track_id}/hls/playlist.m3u8",
            get(playback::api::hls::playlist),
        )
        .route(
            "/playback/tracks/{track_id}/hls/init.mp4",
            get(playback::api::hls::init),
        )
        .route(
            "/playback/tracks/{track_id}/hls/segment/{index}",
            get(playback::api::hls::segment),
        )
        .route(
            "/playback/tracks/{track_id}/artwork",
            get(music_library::api::native::artwork),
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
        .merge(crate::features::playlists::admin_api::routes().with_state(
            crate::features::playlists::admin_api::AdminState {
                playlists: std::sync::Arc::clone(&state.playlists),
                credential: state.access(),
            },
        ))
        .merge(crate::features::acquisition::api::routes().with_state(
            crate::features::acquisition::api::AcquisitionState {
                service: state.acquisition(),
                credential: state.access(),
            },
        ))
        .merge(
            crate::features::discovery::artist_info_api::routes().with_state(
                crate::features::discovery::artist_info_api::ArtistInfoState::with_defaults(
                    std::sync::Arc::clone(&state.library),
                    state.access(),
                    state.metadata_profile().clone(),
                    state.metadata_language().to_owned(),
                    state.discovery_service(),
                    state.metadata_service(),
                ),
            ),
        )
        .merge(
            listens::delivery_routes().with_state(listens::ListenDeliveryState {
                delivery: state.delivery(),
                credential: state.access(),
            }),
        )
        .merge(crate::features::listens::destinations::routes().with_state(
            crate::features::listens::destinations::DestinationState::new(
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
