use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use uuid::Uuid;

use super::*;
use crate::auth::users::domain::User;

// test-local fixture standing in for postgres; lives and dies with this
// module instead of shipping as product surface
struct StubRepository {
    users: Mutex<HashMap<String, User>>,
}

impl StubRepository {
    fn insert_user(&self, user: User) {
        self.users
            .lock()
            .expect("users lock")
            .insert(user.username.to_lowercase(), user);
    }
}

#[async_trait]
impl CredentialRepository for StubRepository {
    async fn find_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<User>, CredentialStoreError> {
        Ok(self
            .users
            .lock()
            .expect("users lock")
            .get(&username.to_lowercase())
            .cloned())
    }

    async fn list_users(&self) -> Result<Vec<User>, CredentialStoreError> {
        let mut users: Vec<User> = self
            .users
            .lock()
            .expect("users lock")
            .values()
            .cloned()
            .collect();
        users.sort_by(|a, b| {
            a.username
                .to_lowercase()
                .cmp(&b.username.to_lowercase())
                .then_with(|| a.id.as_uuid().cmp(&b.id.as_uuid()))
        });
        Ok(users)
    }

    async fn find_user_by_id(&self, id: UserId) -> Result<Option<User>, CredentialStoreError> {
        Ok(self
            .users
            .lock()
            .expect("users lock")
            .values()
            .find(|user| user.id == id)
            .cloned())
    }
}

struct Fixture {
    service: UserDirectory,
    repository: Arc<StubRepository>,
    user_id: UserId,
}

fn fixture() -> Fixture {
    let repository = Arc::new(StubRepository {
        users: Mutex::new(HashMap::new()),
    });
    let user_id = UserId::from_uuid(Uuid::now_v7());
    repository.insert_user(User {
        id: user_id,
        username: "flynn".to_string(),
        display_name: "Flynn".to_string(),
        role: UserRole::Member,
    });
    Fixture {
        service: UserDirectory::new(repository.clone()),
        repository,
        user_id,
    }
}

#[tokio::test]
async fn user_reads_by_id() {
    let fixture = fixture();
    let user = fixture
        .service
        .user(fixture.user_id)
        .await
        .expect("storage succeeds");
    assert_eq!(user.map(|user| user.username), Some("flynn".to_string()));
    assert_eq!(
        fixture
            .service
            .user(UserId::from_uuid(Uuid::now_v7()))
            .await
            .expect("storage succeeds"),
        None
    );
}

#[tokio::test]
async fn visible_user_returns_the_viewer() {
    let fixture = fixture();
    let viewer = Principal {
        user_id: fixture.user_id,
        role: UserRole::Member,
    };

    let user = fixture
        .service
        .visible_user(&viewer, "flynn")
        .await
        .expect("storage succeeds");
    assert_eq!(user.map(|user| user.username), Some("flynn".to_string()));
}

#[tokio::test]
async fn visible_user_hides_other_and_unknown_users() {
    let fixture = fixture();
    fixture.repository.insert_user(User {
        id: UserId::from_uuid(Uuid::now_v7()),
        username: "other".to_string(),
        display_name: "Other".to_string(),
        role: UserRole::Member,
    });
    let viewer = Principal {
        user_id: fixture.user_id,
        role: UserRole::Member,
    };

    for username in ["other", "nobody"] {
        let user = fixture
            .service
            .visible_user(&viewer, username)
            .await
            .expect("storage succeeds");
        assert!(user.is_none(), "username: {username}");
    }
}

#[tokio::test]
async fn directory_is_scoped_by_role() {
    let fixture = fixture();
    let admin_id = UserId::from_uuid(Uuid::now_v7());
    fixture.repository.insert_user(User {
        id: admin_id,
        username: "root".to_string(),
        display_name: "Root".to_string(),
        role: UserRole::Admin,
    });

    let member = Principal {
        user_id: fixture.user_id,
        role: UserRole::Member,
    };
    let listed = fixture
        .service
        .directory(&member)
        .await
        .expect("storage succeeds");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].username, "flynn");
    assert_eq!(listed[0].role, UserRole::Member);

    let admin = Principal {
        user_id: admin_id,
        role: UserRole::Admin,
    };
    let listed = fixture
        .service
        .directory(&admin)
        .await
        .expect("storage succeeds");
    assert_eq!(
        listed
            .iter()
            .map(|user| user.username.as_str())
            .collect::<Vec<_>>(),
        vec!["flynn", "root"]
    );
}
