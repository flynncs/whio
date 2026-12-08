use crate::features::auth::sessions::{NativeAuthService, NativeAuthStoreError};

pub(crate) async fn link_identity(
    service: &NativeAuthService,
    username: &str,
    issuer: &str,
    subject: &str,
) -> Result<(), NativeAuthStoreError> {
    let identity = service.link(username, issuer, subject).await?;
    println!("linked {issuer} {subject} to {username} ({})", identity.id);
    Ok(())
}

pub(crate) async fn unlink_identity(
    service: &NativeAuthService,
    issuer: &str,
    subject: &str,
) -> Result<bool, NativeAuthStoreError> {
    let removed = service.unlink(issuer, subject).await?;
    if removed {
        println!("unlinked {issuer} {subject}; its sessions are ended");
    }
    Ok(removed)
}

pub(crate) async fn list_identities(
    service: &NativeAuthService,
    username: &str,
) -> Result<(), NativeAuthStoreError> {
    for identity in service.identities(username).await? {
        println!("{}\t{}\t{}", identity.id, identity.issuer, identity.subject);
    }
    Ok(())
}

pub(crate) async fn end_sessions(
    service: &NativeAuthService,
    username: &str,
) -> Result<(), NativeAuthStoreError> {
    let count = service.end_user_sessions(username).await?;
    println!("ended {count} session(s) for {username}");
    Ok(())
}
