use std::sync::Arc;

use chrono::DateTime;
use sqlx::PgPool;
use uuid::Uuid;

use crate::features::auth::users::domain::{Principal, UserId, UserRole};
use crate::features::playlists::managed::{
    ManagedPlaylistKind, ManagedPlaylistProvision, ManagedPlaylistRefresh, ManagedPlaylistService,
    ManagedPlaylistStore, PostgresManagedPlaylistStore,
};
use crate::features::playlists::{
    CommentPatch, MoveTarget, OccurrenceSelector, PlaylistEntryChange, PlaylistMetadataPatch,
    PlaylistStore,
};
use crate::features::{
    music_library::{
        catalogue::LibraryService,
        domain::{PlaylistId, ProviderId, SourceIdentity, SourceScope, TrackId, TrackMetadata},
        storage::contracts::{
            CatalogueWrite, LibraryRead, SourceLookup, StateStore, TrackRepositoryError,
        },
        test_support::PostgresTrackRepository,
    },
    playlists::{PlaylistEdit, PlaylistError, PlaylistService},
};
use whio_platform::clock::Clock;

fn local_source(external_id: &str) -> SourceIdentity {
    SourceIdentity::new(
        ProviderId::new("local".to_owned()).unwrap(),
        SourceScope::Named("/music".to_owned()),
        external_id.to_owned(),
    )
    .unwrap()
}

fn metadata(title: &str) -> TrackMetadata {
    TrackMetadata::from_names(title.to_owned(), vec!["Artist".to_owned()], Some(1_000)).unwrap()
}

fn service(store: &Arc<PostgresTrackRepository>) -> PlaylistService {
    let library = Arc::new(LibraryService::new(
        Arc::clone(store) as Arc<dyn LibraryRead>,
        Arc::clone(store) as Arc<dyn SourceLookup>,
        Arc::clone(store) as Arc<dyn StateStore>,
    ));

    PlaylistService::new(
        Arc::new(crate::features::playlists::playlists_over(store))
            as Arc<dyn crate::features::playlists::PlaylistStore>,
        library,
    )
}

async fn track(store: &Arc<PostgresTrackRepository>, name: &str) -> TrackId {
    store
        .get_or_create(local_source(&format!("{name}.flac")), metadata(name))
        .await
        .unwrap()
        .id()
        .clone()
}

fn edit<'a>(name: Option<&'a str>, additions: &'a [TrackId]) -> PlaylistEdit<'a> {
    PlaylistEdit {
        name,
        comment: None,
        public: None,
        additions,
        removals: Vec::new(),
    }
}

fn metadata_patch(name: Option<&str>) -> PlaylistMetadataPatch {
    PlaylistMetadataPatch {
        name: name.map(str::to_owned),
        ..PlaylistMetadataPatch::default()
    }
}

fn admin(user: Uuid) -> Principal {
    Principal {
        user_id: UserId::from_uuid(user),
        role: UserRole::Admin,
    }
}

fn member(user: Uuid) -> Principal {
    Principal {
        user_id: UserId::from_uuid(user),
        role: UserRole::Member,
    }
}

struct Fixture {
    store: Arc<PostgresTrackRepository>,
    service: PlaylistService,
    owner: Uuid,
    target: Uuid,
    admin: Uuid,
}

async fn fixture(pool: PgPool) -> Fixture {
    let store = Arc::new(PostgresTrackRepository::new(pool.clone()));
    let provision = crate::features::auth::users::provision(pool.clone());
    let owner = provision
        .create_user("transfer-owner", "Owner")
        .await
        .unwrap();
    let target = provision
        .create_user("transfer-target", "Target")
        .await
        .unwrap();
    let admin = provision
        .create_user("transfer-admin", "Admin")
        .await
        .unwrap();
    provision.assign_admin("transfer-admin").await.unwrap();

    Fixture {
        service: service(&store),
        store,
        owner,
        target,
        admin,
    }
}

impl Fixture {
    async fn shared_playlist(&self) -> (PlaylistId, TrackId) {
        let first = track(&self.store, "First").await;
        let playlist = self
            .service
            .create(self.owner, "road trip", None)
            .await
            .unwrap();
        assert!(
            self.service
                .add_track(self.owner, playlist.id(), &first)
                .await
                .unwrap()
        );
        self.service
            .update(self.owner, playlist.id(), "road trip", None, true)
            .await
            .unwrap()
            .unwrap();

        (playlist.id().clone(), first)
    }
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn an_admin_transfer_hands_read_and_edit_to_the_new_owner(pool: PgPool) {
    let fixture = fixture(pool).await;
    let (playlist_id, first) = fixture.shared_playlist().await;
    let before = crate::features::playlists::playlists_over(&fixture.store)
        .find_playlist(&playlist_id)
        .await
        .unwrap()
        .unwrap();

    let transferred = fixture
        .service
        .transfer_owner(
            &admin(fixture.admin),
            &playlist_id,
            UserId::from_uuid(fixture.target),
        )
        .await
        .unwrap();

    assert_eq!(transferred.owner_id(), fixture.target);
    assert_eq!(transferred.owner_username(), "transfer-target");
    assert_eq!(
        transferred.revision(),
        before.revision(),
        "a transfer changes the owner, not the entries"
    );
    assert_eq!(transferred.name(), before.name());

    let owned = fixture
        .service
        .detail(fixture.target, &playlist_id)
        .await
        .unwrap()
        .expect("the new owner reads the playlist");
    assert!(owned.editable);
    assert_eq!(owned.playlist.owner_id(), fixture.target);
    assert!(
        fixture
            .service
            .edit(fixture.target, &playlist_id, edit(Some("mine now"), &[]))
            .await
            .unwrap(),
        "the new owner edits the playlist"
    );
    assert_eq!(
        fixture
            .service
            .detail(fixture.target, &playlist_id)
            .await
            .unwrap()
            .unwrap()
            .playlist
            .name(),
        "mine now"
    );

    let shared = fixture
        .service
        .detail(fixture.owner, &playlist_id)
        .await
        .unwrap()
        .expect("the public playlist stays readable by its former owner");
    assert!(!shared.editable);
    assert_eq!(
        shared.playlist.owner_id(),
        fixture.target,
        "the read reports the new owner, not the caller"
    );
    assert!(
        !fixture
            .service
            .edit(fixture.owner, &playlist_id, edit(Some("hijack"), &[]))
            .await
            .unwrap(),
        "the former owner can no longer edit"
    );
    assert!(
        !fixture
            .service
            .add_track(fixture.owner, &playlist_id, &first)
            .await
            .unwrap(),
        "the former owner cannot add to the playlist either"
    );
    assert_eq!(
        crate::features::playlists::playlists_over(&fixture.store)
            .find_playlist(&playlist_id)
            .await
            .unwrap()
            .unwrap()
            .name(),
        "mine now",
        "the refused edits changed nothing"
    );

    assert_eq!(fixture.service.list(fixture.target).await.unwrap().len(), 1);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_non_admin_transfer_is_refused_and_changes_nothing(pool: PgPool) {
    let fixture = fixture(pool).await;
    let (playlist_id, _) = fixture.shared_playlist().await;
    let before = crate::features::playlists::playlists_over(&fixture.store)
        .find_playlist(&playlist_id)
        .await
        .unwrap()
        .unwrap();

    let error = fixture
        .service
        .transfer_owner(
            &member(fixture.owner),
            &playlist_id,
            UserId::from_uuid(fixture.target),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, PlaylistError::Forbidden));
    assert_eq!(
        crate::features::playlists::playlists_over(&fixture.store)
            .find_playlist(&playlist_id)
            .await
            .unwrap()
            .unwrap(),
        before,
        "a refused transfer writes nothing"
    );
    let read = fixture
        .service
        .detail(fixture.target, &playlist_id)
        .await
        .unwrap()
        .expect("the unchanged playlist is still public");
    assert_eq!(read.playlist.owner_id(), fixture.owner);
    assert!(!read.editable);
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_transfer_to_the_current_owner_reports_the_playlist_unchanged(pool: PgPool) {
    let fixture = fixture(pool).await;
    let (playlist_id, _) = fixture.shared_playlist().await;
    let before = crate::features::playlists::playlists_over(&fixture.store)
        .find_playlist(&playlist_id)
        .await
        .unwrap()
        .unwrap();

    let transferred = fixture
        .service
        .transfer_owner(
            &admin(fixture.admin),
            &playlist_id,
            UserId::from_uuid(fixture.owner),
        )
        .await
        .unwrap();

    assert_eq!(
        transferred, before,
        "a transfer to the current owner reports the playlist unchanged"
    );
    assert_eq!(transferred.revision(), before.revision());
    assert_eq!(transferred.updated_at(), before.updated_at());
    assert_eq!(
        fixture
            .service
            .detail(fixture.owner, &playlist_id)
            .await
            .unwrap()
            .unwrap()
            .playlist,
        before
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn an_admin_edits_a_playlist_they_do_not_own_but_a_non_admin_still_cannot(pool: PgPool) {
    let fixture = fixture(pool).await;
    let first = track(&fixture.store, "First").await;
    let second = track(&fixture.store, "Second").await;
    let playlist = fixture
        .service
        .create(fixture.owner, "private", None)
        .await
        .unwrap();
    assert!(
        fixture
            .service
            .add_track(fixture.owner, playlist.id(), &first)
            .await
            .unwrap()
    );

    let edited = fixture
        .service
        .write_at_revision_as(
            &admin(fixture.admin),
            playlist.id(),
            None,
            metadata_patch(Some("curated")),
            PlaylistEntryChange::Apply {
                removals: Vec::new(),
                additions: vec![second.clone()],
            },
        )
        .await
        .unwrap()
        .expect("an admin edits a playlist they do not own");
    assert_eq!(edited.name(), "curated");
    assert_eq!(edited.track_count(), 2);
    assert_eq!(edited.owner_id(), fixture.owner);

    assert!(
        fixture
            .service
            .write_at_revision_as(
                &member(fixture.target),
                playlist.id(),
                None,
                metadata_patch(Some("hijack")),
                PlaylistEntryChange::Apply {
                    removals: Vec::new(),
                    additions: vec![second.clone()],
                },
            )
            .await
            .unwrap()
            .is_none(),
        "a non-admin still cannot edit a playlist they do not own"
    );
    let after = crate::features::playlists::playlists_over(&fixture.store)
        .find_playlist(playlist.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.name(), "curated");
    assert_eq!(after.track_count(), 2);

    assert!(
        fixture
            .service
            .write_at_revision(
                fixture.admin,
                playlist.id(),
                None,
                metadata_patch(Some("owner only")),
                PlaylistEntryChange::Unchanged,
            )
            .await
            .unwrap()
            .is_none(),
        "the owner-only write does not admit an admin"
    );
    assert!(
        fixture
            .service
            .edit(fixture.owner, playlist.id(), edit(Some("theirs"), &[]))
            .await
            .unwrap(),
        "the owner's own edit path is unchanged"
    );

    let error = fixture
        .service
        .write_at_revision_as(
            &admin(fixture.admin),
            playlist.id(),
            Some(after.revision() + 5),
            metadata_patch(Some("stale")),
            PlaylistEntryChange::Unchanged,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, PlaylistError::Conflict { .. }),
        "the admin entry point keeps the revision contract"
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn a_failed_transfer_leaves_the_previous_owner(pool: PgPool) {
    let fixture = fixture(pool).await;
    let (playlist_id, _) = fixture.shared_playlist().await;
    let before = crate::features::playlists::playlists_over(&fixture.store)
        .find_playlist(&playlist_id)
        .await
        .unwrap()
        .unwrap();

    let error = crate::features::playlists::playlists_over(&fixture.store)
        .transfer_playlist_owner(&playlist_id, Uuid::now_v7())
        .await
        .unwrap_err();
    assert!(matches!(error, TrackRepositoryError::InvalidData));
    assert_eq!(
        crate::features::playlists::playlists_over(&fixture.store)
            .find_playlist(&playlist_id)
            .await
            .unwrap()
            .unwrap(),
        before,
        "a failed update leaves the previous owner intact"
    );

    let error = fixture
        .service
        .transfer_owner(
            &admin(fixture.admin),
            &PlaylistId::from_uuid(Uuid::now_v7()),
            UserId::from_uuid(fixture.target),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, PlaylistError::NotFound));
    assert_eq!(
        crate::features::playlists::playlists_over(&fixture.store)
            .find_playlist(&playlist_id)
            .await
            .unwrap()
            .unwrap(),
        before
    );

    assert!(
        fixture
            .service
            .transfer_owner(
                &member(fixture.owner),
                &playlist_id,
                UserId::from_uuid(fixture.target)
            )
            .await
            .is_err()
    );
    assert_eq!(
        crate::features::playlists::playlists_over(&fixture.store)
            .find_playlist(&playlist_id)
            .await
            .unwrap()
            .unwrap(),
        before
    );
}

#[sqlx::test(migrator = "whio_db::MIGRATOR")]
async fn readonly_managed_playlists_reject_all_mutations_and_fork_into_editable_copies(
    pool: PgPool,
) {
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let managed_store: Arc<dyn ManagedPlaylistStore> =
        Arc::new(PostgresManagedPlaylistStore::new(pool.clone()));
    let managed = ManagedPlaylistService::new(managed_store, Clock::from_fn(move || now));
    let fixture = fixture(pool).await;
    let t1 = track(&fixture.store, "Track One").await;
    let t2 = track(&fixture.store, "Track Two").await;

    let owned_spec = ManagedPlaylistProvision::new(
        fixture.owner,
        "Daylist",
        Some("Morning momentum"),
        false,
        "personal.daylist",
        ManagedPlaylistKind::Daylist,
        Some("Made for You"),
        &["daylist".to_owned()],
        serde_json::json!({}),
        14_400,
        now,
        true,
    )
    .unwrap();
    let owned_managed = managed.provision(&owned_spec).await.unwrap();

    let owned_refresh = ManagedPlaylistRefresh::new(
        None,
        CommentPatch::Keep,
        vec![t1.clone(), t2.clone()],
        now,
        now,
        None,
        false,
    )
    .unwrap();
    managed
        .apply_refresh(&owned_managed.playlist_id, &owned_refresh)
        .await
        .unwrap();

    let detail = fixture
        .service
        .detail(fixture.owner, &owned_managed.playlist_id)
        .await
        .unwrap()
        .unwrap();
    assert!(!detail.editable);
    assert!(detail.playlist.is_readonly());

    assert!(matches!(
        fixture
            .service
            .update(
                fixture.owner,
                &owned_managed.playlist_id,
                "Renamed",
                None,
                false
            )
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .add_track(fixture.owner, &owned_managed.playlist_id, &t1)
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .edit(
                fixture.owner,
                &owned_managed.playlist_id,
                edit(Some("Hacked"), std::slice::from_ref(&t1))
            )
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .write_at_revision_as(
                &admin(fixture.admin),
                &owned_managed.playlist_id,
                None,
                metadata_patch(Some("Admin Edit")),
                PlaylistEntryChange::Unchanged,
            )
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .move_entry(
                fixture.owner,
                &owned_managed.playlist_id,
                OccurrenceSelector::Index(0),
                MoveTarget::End,
                None,
            )
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .create_or_append(
                fixture.owner,
                Some(owned_managed.playlist_id.clone()),
                "Replaced",
                std::slice::from_ref(&t1),
            )
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .delete(fixture.owner, &owned_managed.playlist_id)
            .await,
        Err(PlaylistError::Readonly)
    ));
    assert!(matches!(
        fixture
            .service
            .transfer_owner(
                &admin(fixture.admin),
                &owned_managed.playlist_id,
                UserId::from_uuid(fixture.target),
            )
            .await,
        Err(PlaylistError::Readonly)
    ));

    // A stranger cannot even detect a private readonly managed playlist via write attempts
    assert!(matches!(
        fixture
            .service
            .update(
                fixture.target,
                &owned_managed.playlist_id,
                "Probe",
                None,
                false
            )
            .await,
        Ok(None)
    ));

    // Forking a shared public managed playlist creates an editable personal copy
    let curator = managed.ensure_system_curator().await.unwrap();
    let public_spec = ManagedPlaylistProvision::new(
        curator,
        "Gym Music",
        Some("Heavy lifting"),
        true,
        "mood.gym",
        ManagedPlaylistKind::Algotorial,
        Some("Moods"),
        &["gym".to_owned()],
        serde_json::json!({}),
        86_400,
        now,
        true,
    )
    .unwrap();
    let public_managed = managed.provision(&public_spec).await.unwrap();
    let public_refresh = ManagedPlaylistRefresh::new(
        None,
        CommentPatch::Keep,
        vec![t2.clone(), t1.clone()],
        now,
        now,
        None,
        false,
    )
    .unwrap();
    managed
        .apply_refresh(&public_managed.playlist_id, &public_refresh)
        .await
        .unwrap();

    assert!(matches!(
        fixture
            .service
            .delete(fixture.target, &public_managed.playlist_id)
            .await,
        Err(PlaylistError::Readonly)
    ));

    let forked = fixture
        .service
        .fork(
            fixture.target,
            &public_managed.playlist_id,
            Some("My Gym Snapshot"),
        )
        .await
        .unwrap()
        .expect("visible managed playlist can be forked");

    assert_ne!(forked.playlist.id(), &public_managed.playlist_id);
    assert_eq!(forked.playlist.owner_id(), fixture.target);
    assert_eq!(forked.playlist.name(), "My Gym Snapshot");
    assert_eq!(forked.playlist.comment(), Some("Heavy lifting"));
    assert!(!forked.playlist.is_readonly());
    assert!(forked.editable);
    let forked_tracks: Vec<TrackId> = forked
        .entries
        .iter()
        .map(|entry| entry.track().track().id().clone())
        .collect();
    assert_eq!(forked_tracks, vec![t2, t1]);
}
