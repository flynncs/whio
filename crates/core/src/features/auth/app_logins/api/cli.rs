use uuid::Uuid;

use crate::features::auth::app_logins::{
    Facade, FacadeAccountId,
    provisioning::{FacadeProvisioningError, FacadeProvisioningService, IssuedCredential},
};
use crate::features::auth::users::secrets::CredentialKey;

pub(crate) async fn create_account(
    service: &FacadeProvisioningService,
    key: &CredentialKey,
    owner: &str,
    facade: Facade,
    username: &str,
    label: &str,
) -> Result<(), FacadeProvisioningError> {
    let issued = service
        .create_account(key, owner, facade, username, label)
        .await?;
    print_issued(facade, username, &issued);
    Ok(())
}

pub(crate) async fn add_password(
    service: &FacadeProvisioningService,
    key: &CredentialKey,
    account: FacadeAccountId,
    label: &str,
) -> Result<(), FacadeProvisioningError> {
    let issued = service.add_app_password(key, account, label).await?;
    println!("account id: {}", issued.account_id);
    println!("credential id: {}", issued.credential_id);
    println!("password: {}", issued.secret);
    eprintln!("save this password; it is not shown again");
    Ok(())
}

pub(crate) async fn list_accounts(
    service: &FacadeProvisioningService,
    owner: &str,
) -> Result<(), FacadeProvisioningError> {
    for listed in service.list_accounts(owner).await? {
        let account = listed.account;
        println!(
            "{}\t{}\t{}\t{}{}",
            account.id,
            account.facade,
            account.username,
            account.label,
            if account.migrated { "\t(migrated)" } else { "" }
        );
    }
    Ok(())
}

pub(crate) async fn revoke(
    service: &FacadeProvisioningService,
    id: Uuid,
) -> Result<bool, FacadeProvisioningError> {
    let revoked = service.revoke(id).await?;
    if revoked {
        println!("revoked {id}");
    }
    Ok(revoked)
}

fn print_issued(facade: Facade, username: &str, issued: &IssuedCredential) {
    println!("account id: {}", issued.account_id);
    println!("credential id: {}", issued.credential_id);
    println!("facade: {facade}");
    println!("username: {username}");
    println!("password: {}", issued.secret);
    eprintln!("save this password; it is not shown again");
}
