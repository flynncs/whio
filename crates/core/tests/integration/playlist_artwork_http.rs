//! Playlist covers through `getCoverArt`: a 2×2 mosaic of distinct track
//! covers, a single cover when there are fewer, revisioned ids, validators,
//! and refusals.

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use whio_core::features::playlists::PlaylistStore;
use whio_core::features::{
    auth::users::{
        domain::{User, UserId, UserRole},
        secrets::CredentialKey,
    },
    music_library::{
        artwork::{ArtworkService, CoverArtTarget, default_host_suffixes},
        domain::{PlaylistId, ProviderId, SourceIdentity, SourceScope, TrackId, TrackMetadata},
        test_support::{CatalogueWrite, PlaylistCovers, PostgresTrackRepository, SourceFileFacts},
    },
};

use crate::support::{
    self, StorePorts,
    credentials::{MemoryCredentialStore, TEST_PASSWORD},
    router_with_artwork,
};

const RED: [u8; 3] = [230, 20, 20];
const GREEN: [u8; 3] = [20, 230, 20];
const BLUE: [u8; 3] = [20, 20, 230];
const YELLOW: [u8; 3] = [230, 230, 20];

struct Fixture {
    app: Router,
    repository: Arc<PostgresTrackRepository>,
    pool: PgPool,
    owner: Uuid,
    _root: TempRoot,
}

struct TempRoot(std::path::PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png(colour: [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(64, 64, image::Rgb(colour));
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();

    encoded.into_inner()
}

async fn fixture(pool: PgPool) -> Fixture {
    let key = CredentialKey::from_base64(&STANDARD_NO_PAD.encode([17u8; 32])).unwrap();
    let store = Arc::new(MemoryCredentialStore::new());
    let user_id = UserId::from_uuid(Uuid::now_v7());
    store.insert_user(User {
        id: user_id,
        username: "test-user".to_owned(),
        display_name: "Integration Test".to_owned(),
        role: UserRole::Member,
    });
    store.insert_app_password(&key, TEST_PASSWORD, user_id);
    let credential = crate::support::credentials::memory_access(
        store,
        key,
        whio_core::features::auth::users::LoginThrottleConfig::default(),
    );

    let owner = user_id.as_uuid();
    sqlx::query("INSERT INTO users (id, username, display_name) VALUES ($1, $2, $2)")
        .bind(owner)
        .bind("test-user")
        .execute(&pool)
        .await
        .unwrap();

    let repository = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let ports = StorePorts {
        store: Arc::clone(&repository),
    };
    let (search, library) = ports.bare_catalogue();
    let artwork = Arc::new(
        ArtworkService::new(ports.library(), ports.sources(), default_host_suffixes())
            .with_playlist_covers(Arc::new(
                whio_core::features::playlists::PostgresPlaylistStore::new(
                    repository.pool().clone(),
                ),
            ) as Arc<dyn PlaylistCovers>),
    );
    let playback = ports.streaming(Vec::new());
    let root = std::env::temp_dir().join(format!("whio-playlist-art-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).unwrap();

    Fixture {
        app: router_with_artwork(credential, search, library, playback, artwork),
        repository,
        pool,
        owner,
        _root: TempRoot(root),
    }
}

/// A local track whose folder carries `cover.png` in `colour`.
async fn pictured_track(fixture: &Fixture, name: &str, colour: [u8; 3]) -> TrackId {
    let directory = fixture._root.0.join(name);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tagged.flac"),
        directory.join("a.flac"),
    )
    .unwrap();
    std::fs::write(directory.join("cover.png"), png(colour)).unwrap();

    let source = SourceIdentity::new(
        ProviderId::new("local".to_owned()).unwrap(),
        SourceScope::Named(directory.display().to_string()),
        format!("recording-{name}"),
    )
    .unwrap();
    let track = fixture
        .repository
        .get_or_create(
            source.clone(),
            TrackMetadata::from_names(name.to_owned(), vec!["Artist".to_owned()], Some(1_000))
                .unwrap(),
        )
        .await
        .unwrap();
    fixture
        .repository
        .set_source_file_facts(
            &source,
            &SourceFileFacts {
                path: Some("a.flac".to_owned()),
                size_bytes: std::fs::metadata(directory.join("a.flac")).unwrap().len(),
                modified_at: None,
                missing_at: None,
                content_type: None,
                suffix: Some("flac".to_owned()),
                container: None,
                codec: None,
                bitrate_kbps: None,
                sample_rate_hz: None,
                bit_depth: None,
                channels: None,
                facts_version: 0,
                acoustid_fingerprint: None,
            },
        )
        .await
        .unwrap();

    track.id().clone()
}

async fn playlist(fixture: &Fixture, name: &str, tracks: &[&TrackId]) -> PlaylistId {
    let playlist = whio_core::features::playlists::PostgresPlaylistStore::new(
        fixture.repository.pool().clone(),
    )
    .create_playlist(fixture.owner, name, None)
    .await
    .unwrap();
    for track in tracks {
        assert!(
            whio_core::features::playlists::PostgresPlaylistStore::new(
                fixture.repository.pool().clone()
            )
            .add_playlist_track(fixture.owner, playlist.id(), track)
            .await
            .unwrap()
        );
    }

    playlist.id().clone()
}

async fn cover_id(fixture: &Fixture, id: &PlaylistId) -> String {
    let playlist = whio_core::features::playlists::PostgresPlaylistStore::new(
        fixture.repository.pool().clone(),
    )
    .find_playlist(id)
    .await
    .unwrap()
    .unwrap();

    CoverArtTarget::playlist(playlist.id(), playlist.cover_revision()).encode()
}

async fn cover_art(fixture: &Fixture, id: &str, query: &str, validator: Option<&str>) -> Response {
    let mut builder = Request::builder()
        .uri(format!(
            "/rest/getCoverArt.view?u=test-user&v=1.16.1&c=test&p={TEST_PASSWORD}&id={id}{query}"
        ))
        .header("x-request-id", support::TEST_REQUEST_ID);
    if let Some(validator) = validator {
        builder = builder.header(header::IF_NONE_MATCH, validator);
    }

    fixture
        .app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn image_of(response: Response) -> (String, image::RgbImage) {
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();

    (
        content_type,
        image::load_from_memory(&bytes).unwrap().to_rgb8(),
    )
}

fn close(image: &image::RgbImage, x: u32, y: u32, expected: [u8; 3]) -> bool {
    image
        .get_pixel(x, y)
        .0
        .iter()
        .zip(expected)
        .all(|(actual, expected)| actual.abs_diff(expected) < 32)
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn four_distinct_covers_make_a_two_by_two_mosaic(pool: PgPool) {
    let fixture = fixture(pool).await;
    let red = pictured_track(&fixture, "red", RED).await;
    let green = pictured_track(&fixture, "green", GREEN).await;
    let blue = pictured_track(&fixture, "blue", BLUE).await;
    let yellow = pictured_track(&fixture, "yellow", YELLOW).await;
    let id = playlist(&fixture, "Mix", &[&red, &red, &green, &blue, &yellow]).await;
    let cover = cover_id(&fixture, &id).await;
    assert!(cover.starts_with(&format!("pl-{id}-r")));

    let (content_type, mosaic) = image_of(cover_art(&fixture, &cover, "", None).await).await;
    assert_eq!(content_type, "image/jpeg");
    assert_eq!(mosaic.dimensions(), (600, 600));
    assert!(
        close(&mosaic, 150, 150, RED),
        "a repeated track is drawn once"
    );
    assert!(close(&mosaic, 450, 150, GREEN));
    assert!(close(&mosaic, 150, 450, BLUE));
    assert!(close(&mosaic, 450, 450, YELLOW));

    let (_, small) = image_of(cover_art(&fixture, &cover, "&size=200", None).await).await;
    assert_eq!(small.dimensions(), (200, 200));

    for alias in [format!("pl-{id}"), format!("pl-{id}-r999"), id.to_string()] {
        let (_, served) = image_of(cover_art(&fixture, &alias, "", None).await).await;
        assert_eq!(served.dimensions(), (600, 600), "{alias}");
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn fewer_than_four_distinct_covers_serve_the_first_one(pool: PgPool) {
    let fixture = fixture(pool).await;
    let red = pictured_track(&fixture, "red", RED).await;
    let green = pictured_track(&fixture, "green", GREEN).await;
    let id = playlist(&fixture, "Pair", &[&red, &green, &red]).await;

    let (content_type, cover) =
        image_of(cover_art(&fixture, &cover_id(&fixture, &id).await, "", None).await).await;

    assert_eq!(content_type, "image/png");
    assert_eq!(cover.dimensions(), (64, 64));
    assert!(close(&cover, 32, 32, RED));
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn edits_and_curated_artwork_change_the_cover_id_and_validator(pool: PgPool) {
    let fixture = fixture(pool).await;
    let tracks = [
        pictured_track(&fixture, "red", RED).await,
        pictured_track(&fixture, "green", GREEN).await,
        pictured_track(&fixture, "blue", BLUE).await,
        pictured_track(&fixture, "yellow", YELLOW).await,
    ];
    let id = playlist(&fixture, "Mix", &[&tracks[0], &tracks[1], &tracks[2]]).await;
    let before = cover_id(&fixture, &id).await;

    let response = cover_art(&fixture, &before, "", None).await;
    let etag = response.headers()[header::ETAG]
        .to_str()
        .unwrap()
        .to_owned();
    let revalidated = cover_art(&fixture, &before, "", Some(&etag)).await;
    assert_eq!(revalidated.status(), StatusCode::NOT_MODIFIED);

    assert!(
        whio_core::features::playlists::PostgresPlaylistStore::new(
            fixture.repository.pool().clone()
        )
        .add_playlist_track(fixture.owner, &id, &tracks[3])
        .await
        .unwrap()
    );
    let edited = cover_id(&fixture, &id).await;
    assert_ne!(edited, before, "an edit changes the cover id");
    let (content_type, _) = image_of(cover_art(&fixture, &edited, "", Some(&etag)).await).await;
    assert_eq!(
        content_type, "image/jpeg",
        "the stale validator no longer matches"
    );

    sqlx::query(
        "INSERT INTO managed_playlists \
         (playlist_id, owner_id, template_key, kind, refresh_cadence_seconds, next_refresh_at, \
          artwork_source_url, artwork_revision) \
         VALUES ($1, $2, 'test:art', 'editorial_chart', 86400, now(), \
                 'https://blocked.example/editorial.jpg', 1)",
    )
    .bind(id.as_uuid())
    .bind(fixture.owner)
    .execute(&fixture.pool)
    .await
    .unwrap();
    let curated = cover_id(&fixture, &id).await;
    assert_ne!(curated, edited, "new curated artwork changes the cover id");

    let (content_type, mosaic) = image_of(cover_art(&fixture, &curated, "", None).await).await;
    assert_eq!(
        (content_type.as_str(), mosaic.dimensions()),
        ("image/jpeg", (600, 600)),
        "artwork from a host outside the allow-list is never fetched; the mosaic stands in"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn empty_unknown_and_malformed_playlist_covers_are_refused(pool: PgPool) {
    let fixture = fixture(pool).await;
    let empty = playlist(&fixture, "Empty", &[]).await;
    let unknown = PlaylistId::new();

    for id in [format!("pl-{empty}-r1"), format!("pl-{unknown}")] {
        assert_eq!(
            cover_art(&fixture, &id, "", None).await.status(),
            StatusCode::NOT_FOUND,
            "{id}"
        );
    }
    for id in [format!("pl-{empty}-rx"), "pl-nope".to_owned()] {
        assert_eq!(
            cover_art(&fixture, &id, "", None).await.status(),
            StatusCode::BAD_REQUEST,
            "{id}"
        );
    }
}
