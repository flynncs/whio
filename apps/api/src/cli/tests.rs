use super::*;

#[cfg(feature = "postgres-integration")]
#[sqlx::test(migrator = "whio::db::MIGRATOR")]
async fn disabled_acquisition_provides_no_prune_protection_without_reading_storage(
    pool: sqlx::PgPool,
) {
    pool.close().await;
    let vars = whio::platform::config::Vars::from([(
        "WHIO_ACQUISITION_ENABLED".to_owned(),
        "false".to_owned(),
    )]);
    assert!(
        prune_protected_origins(&vars, pool.clone())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        prune_protected_origins(&whio::platform::config::Vars::new(), pool)
            .await
            .unwrap()
            .is_empty()
    );
}

#[test]
fn cli_configuration_errors_do_not_echo_credentials() {
    let error = CliError::from(whio::platform::config::ConfigError::Invalid {
        name: "WHIO_CREDENTIAL_KEY",
        value: "private-key".to_owned(),
        reason: "must be valid base64",
    });
    assert_eq!(
        error.to_string(),
        "invalid WHIO_CREDENTIAL_KEY: must be valid base64"
    );
}

#[test]
fn an_unknown_prune_flag_is_rejected() {
    let result = parse_prune_provider_duplicates(&mut ["--wrong".to_owned()].into_iter());
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn parse_taste_supports_recompute_show_and_import_history() {
    assert!(matches!(
        parse_taste(&mut ["recompute".to_owned(), "flynn".to_owned()].into_iter()),
        Ok(Operation::TasteRecompute { .. })
    ));
    assert!(matches!(
        parse_taste(&mut ["show".to_owned(), "flynn".to_owned()].into_iter()),
        Ok(Operation::TasteShow { .. })
    ));
    assert!(matches!(
        parse_taste(
            &mut [
                "import-history".to_owned(),
                "flynn".to_owned(),
                "history.json".to_owned()
            ]
            .into_iter()
        ),
        Ok(Operation::TasteImportHistory { .. })
    ));
    assert!(matches!(
        parse_taste(&mut ["unknown".to_owned()].into_iter()),
        Err(CliError::Usage(_))
    ));
}

#[test]
fn parse_playlists_supports_generate_fork_discover_and_subscriptions() {
    let pid = Uuid::now_v7().to_string();
    assert!(matches!(
        parse_playlists(
            &mut [
                "generate".to_owned(),
                "flynn".to_owned(),
                "90s boom bap gym session".to_owned(),
                "--name".to_owned(),
                "Gym Boom Bap".to_owned(),
                "--cadence".to_owned(),
                "86400".to_owned(),
            ]
            .into_iter()
        ),
        Ok(Operation::PlaylistsGenerate { .. })
    ));
    assert!(matches!(
        parse_playlists(
            &mut [
                "fork".to_owned(),
                "flynn".to_owned(),
                pid.clone(),
                "My Copy".to_owned()
            ]
            .into_iter()
        ),
        Ok(Operation::PlaylistsFork { .. })
    ));
    assert!(matches!(
        parse_playlists(
            &mut ["discover".to_owned(), "flynn".to_owned(), "gym".to_owned()].into_iter()
        ),
        Ok(Operation::PlaylistsDiscover { .. })
    ));
    assert!(matches!(
        parse_playlists(&mut ["subscribe".to_owned(), "flynn".to_owned(), pid.clone()].into_iter()),
        Ok(Operation::PlaylistsSubscribe {
            subscribed: true,
            ..
        })
    ));
    assert!(matches!(
        parse_playlists(&mut ["unsubscribe".to_owned(), "flynn".to_owned(), pid].into_iter()),
        Ok(Operation::PlaylistsSubscribe {
            subscribed: false,
            ..
        })
    ));
    assert!(matches!(
        parse_playlists(
            &mut [
                "generate".to_owned(),
                "flynn".to_owned(),
                "x".to_owned(),
                "--bad".to_owned()
            ]
            .into_iter()
        ),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_playlists(
            &mut [
                "fork".to_owned(),
                "flynn".to_owned(),
                "not-a-uuid".to_owned()
            ]
            .into_iter()
        ),
        Err(CliError::Usage(_))
    ));
}
