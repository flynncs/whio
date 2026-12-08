mod middleware;
pub(crate) mod openapi;
pub(crate) mod routes;

use axum::{
    Router,
    routing::{get, post},
};

use crate::features::facade_access::Facade;
use crate::features::facade_access::api::http as facade_accounts;
use crate::{
    app::AppState,
    facades,
    features::identity,
    features::{music_library, native_auth, playback},
};
use axum::{Extension, middleware::from_fn};

struct UnconstructedValidator;

#[async_trait::async_trait]
impl identity::destinations::DestinationValidator for UnconstructedValidator {
    async fn validate(
        &self,
        _provider_id: &identity::destinations::DestinationProvider,
        _token: &str,
    ) -> Result<identity::destinations::ValidatedDestination, identity::destinations::ValidationError>
    {
        Err(identity::destinations::ValidationError::Unavailable)
    }
}

pub(crate) fn router(state: AppState) -> Router {
    Router::new()
        .route("/health/live", get(routes::health::live))
        .route("/health/ready", get(routes::health::ready))
        .route("/auth/login", get(native_auth::api::login))
        .route("/auth/callback", get(native_auth::api::callback))
        .route("/auth/logout", post(native_auth::api::logout))
        .route("/api/v1/openapi.json", get(openapi::serve))
        .route("/api/v1/me", get(native_auth::api::me))
        .route(
            "/api/v1/me/sessions",
            get(native_auth::api::sessions).delete(native_auth::api::end_other_sessions),
        )
        .route(
            "/api/v1/me/sessions/{id}",
            axum::routing::delete(native_auth::api::end_session),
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
            get(music_library::api::playlists::list).post(music_library::api::playlists::create),
        )
        .route(
            "/api/v1/playlists/discover",
            get(music_library::api::playlists::discover),
        )
        .route(
            "/api/v1/playlists/generate",
            post(music_library::api::playlists::generate),
        )
        .route(
            "/api/v1/playlists/{id}",
            get(music_library::api::playlists::detail)
                .patch(music_library::api::playlists::update)
                .delete(music_library::api::playlists::remove),
        )
        .route(
            "/api/v1/playlists/{id}/fork",
            post(music_library::api::playlists::fork),
        )
        .route(
            "/api/v1/playlists/{id}/refresh",
            post(music_library::api::playlists::refresh),
        )
        .route(
            "/api/v1/playlists/{id}/subscription",
            axum::routing::put(music_library::api::playlists::subscribe)
                .delete(music_library::api::playlists::unsubscribe),
        )
        .route(
            "/api/v1/playlists/{id}/entries/{entry_id}/move",
            post(music_library::api::playlists::move_entry),
        )
        .route("/api/v1/listens", post(music_library::api::history::submit))
        .route("/api/v1/history", get(music_library::api::history::read))
        .route(
            "/api/v1/activity",
            get(music_library::api::history::activity).post(music_library::api::history::report),
        )
        .route(
            "/api/v1/queue",
            get(music_library::api::queue::read)
                .put(music_library::api::queue::save)
                .delete(music_library::api::queue::clear),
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
        .merge(music_library::api::admin::routes().with_state(
            music_library::api::admin::AdminState {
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
        .merge(music_library::api::artist_info::routes().with_state(
            music_library::api::artist_info::ArtistInfoState::with_defaults(
                std::sync::Arc::clone(&state.library),
                state.access(),
                state.metadata_profile().clone(),
                state.metadata_language().to_owned(),
                state.discovery_service(),
            ),
        ))
        .merge(
            music_library::delivery_routes().with_state(music_library::ListenDeliveryState {
                delivery: state.delivery(),
                credential: state.access(),
            }),
        )
        .merge(
            identity::destinations_router().with_state(identity::DestinationState::new(
                state.destinations().unwrap_or_else(|| {
                    std::sync::Arc::new(identity::disabled_destinations(std::sync::Arc::new(
                        UnconstructedValidator,
                    )))
                }),
                state.access(),
            )),
        )
        .fallback(routes::not_found)
        .layer(axum::middleware::from_fn_with_state(
            std::sync::Arc::clone(&state.client_ip_policy),
            middleware::request_id,
        ))
        .with_state(state)
}
