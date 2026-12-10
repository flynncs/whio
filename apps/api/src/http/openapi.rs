//! The OpenAPI contract for the routes the web app uses. It is generated from
//! the handlers, committed at `contracts/whio-api-v1.openapi.json`, and a test
//! fails when the two drift apart.

use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, SecurityScheme},
};

use crate::http::native::{
    app_logins as facade_accounts, hls, library, listens as history, managed_playlists, playback,
    playlists, queue, sessions as auth,
};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "whio",
        version = "1",
        description = "the native api behind the whio web app. sign in at /auth/login; \
                       every /api route then authenticates with the session cookie. \
                       writes must come from whio's own origin.",
    ),
    paths(
        auth::login,
        auth::logout,
        auth::me,
        auth::sessions,
        auth::end_session,
        auth::end_other_sessions,
        facade_accounts::list,
        facade_accounts::create,
        facade_accounts::rotate_password,
        facade_accounts::revoke,
        managed_playlists::list_managed_playlists,
        managed_playlists::create_managed_playlist,
        managed_playlists::get_managed_playlist,
        managed_playlists::update_managed_playlist,
        managed_playlists::delete_managed_playlist,
        managed_playlists::get_curation_preferences,
        managed_playlists::update_curation_preferences,
        managed_playlists::browse_ytm_charts,
        managed_playlists::browse_ytm_moods,
        managed_playlists::search_ytm_playlists,
        managed_playlists::preview_ytm_playlist,
        library::search,
        library::library_tracks,
        library::library_albums,
        library::album,
        library::library_artists,
        library::artist,
        history::read,
        history::submit,
        history::activity,
        history::report,
        queue::read,
        queue::save,
        queue::clear,
        playback::stream,
        hls::playlist,
        hls::init,
        hls::segment,
        library::artwork,
        playlists::list,
        playlists::create,
        playlists::detail,
        playlists::update,
        playlists::move_entry,
        playlists::remove,
        playlists::discover,
        playlists::generate,
        playlists::fork,
        playlists::refresh,
        playlists::subscribe,
        playlists::unsubscribe,
    ),
    // utoipa collects body schemas by itself, but not the ones in query params
    components(schemas(
        library::TrackOrderParam,
        library::AlbumOrderParam,
        library::ArtistOrderParam,
        library::DirectionParam,
        library::ScopeParam,
        playlists::ManagedKindParam,
    )),
    modifiers(&SessionCookie),
    security(("session" = [])),
)]
pub(crate) struct ApiDoc;

struct SessionCookie;

impl Modify for SessionCookie {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        // utoipa fills this from Cargo.toml, where whio declares none
        openapi.info.license = None;
        openapi
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "session",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(
                    crate::http::native::sessions::SESSION_COOKIE,
                ))),
            );
    }
}

/// `GET /api/v1/openapi.json`, so tools can read the running server's
/// contract.
pub(crate) async fn serve() -> impl axum::response::IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        document(),
    )
}

/// The contract as committed.
pub(crate) fn document() -> String {
    let mut json = ApiDoc::openapi()
        .to_pretty_json()
        .expect("the contract serializes");
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    const COMMITTED: &str = "../../contracts/whio-api-v1.openapi.json";

    /// `WHIO_UPDATE_CONTRACT=1 cargo test openapi` rewrites the file.
    #[test]
    fn the_committed_contract_matches_the_handlers() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(COMMITTED);
        let generated = super::document();
        if std::env::var_os("WHIO_UPDATE_CONTRACT").is_some() {
            std::fs::write(&path, &generated).expect("write the contract");
            return;
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            committed == generated,
            "contracts/whio-api-v1.openapi.json is out of date. \
             run tools/generate-web-api-contract.sh"
        );
    }
}
