use crate::features::auth::users::provisioning::{ProvisioningError, ProvisioningService};

pub(crate) async fn create_user(
    service: &ProvisioningService,
    username: &str,
    display_name: &str,
) -> Result<(), ProvisioningError> {
    let id = service.create_user(username, display_name).await?;
    println!("created user {username} ({id})");
    Ok(())
}

pub(crate) async fn assign_admin(
    service: &ProvisioningService,
    username: &str,
) -> Result<(), ProvisioningError> {
    let role = service.assign_admin(username).await?;
    println!("{username}: {}", role.as_str());
    Ok(())
}
