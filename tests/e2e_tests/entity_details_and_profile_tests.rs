use crate::e2e_tests::{FIRST_ENTITY_SLUG, FIRST_ENTITY_SLUG_CASED};
use crate::utils::ayb::{list_databases, profile, update_profile};
use ayb::client::http::AybClient;
use std::collections::HashMap;

pub async fn test_entity_details_and_profile(
    config_path: &str,
    api_keys: &HashMap<String, Vec<String>>,
    server_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    // List databases from first account using its API key
    list_databases(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG_CASED, // Entity slugs should be case-insensitive
        "csv",
        "Database slug,Type\nanother.sqlite,sqlite\ntest.sqlite,sqlite",
    )?;

    // The CLI doesn't show creation timestamps, so check that the API call
    // behind it returns them for the entity and each of its databases.
    let details = AybClient {
        base_url: server_url.to_string(),
        api_token: Some(api_keys.get("first").unwrap()[0].clone()),
    }
    .entity_details(FIRST_ENTITY_SLUG)
    .await?;
    assert_eq!(details.databases.len(), 2);
    for created_at in details
        .databases
        .iter()
        .map(|database| &database.created_at)
        .chain([&details.created_at])
    {
        let created_at: chrono::DateTime<chrono::Utc> =
            created_at.as_ref().expect("missing created_at").parse()?;
        let age = chrono::Utc::now() - created_at;
        assert!(
            age >= chrono::Duration::zero() && age < chrono::Duration::hours(1),
            "Unexpected created_at: {created_at}"
        );
    }

    // List databases from first account using the API key of the second account
    list_databases(
        config_path,
        &api_keys.get("second").unwrap()[0],
        FIRST_ENTITY_SLUG,
        "csv",
        &format!("No queryable databases owned by {FIRST_ENTITY_SLUG}"),
    )?;

    // Make some partial profile updates and verify profile details upon retrieval
    update_profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG,
        Some("Entity 0"),
        None,
        None,
        None,
        None,
        "Successfully updated profile",
    )?;

    profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG_CASED, // Entity slugs should be case-insensitive
        "csv",
        "Display name,Description,Organization,Location,Links\nEntity 0,null,null,null,",
    )?;

    update_profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG_CASED, // Entity slugs should be case-insensitive
        Some("Entity 0"),
        Some("Entity 0 description"),
        None,
        None,
        None,
        "Successfully updated profile",
    )?;

    profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG,
        "csv",
        "Display name,Description,Organization,Location,Links\nEntity 0,Entity 0 description,null,null,"
    )?;

    profile(
        config_path,
        &api_keys.get("second").unwrap()[0],
        FIRST_ENTITY_SLUG,
        "csv",
        "Display name,Description,Organization,Location,Links\nEntity 0,Entity 0 description,null,null,"
    )?;

    update_profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG,
        None,
        Some("Entity 0 NEW description"),
        Some("Entity 0 organization"),
        None,
        Some(vec!["http://ayb.host/", "http://ayb2.host"]),
        "Successfully updated profile",
    )?;

    profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG,
        "csv",
        "Display name,Description,Organization,Location,Links\nEntity 0,Entity 0 NEW description,Entity 0 organization,null,\"http://ayb.host/,http://ayb2.host\""
    )?;

    profile(
        config_path,
        &api_keys.get("second").unwrap()[0],
        FIRST_ENTITY_SLUG,
        "csv",
        "Display name,Description,Organization,Location,Links\nEntity 0,Entity 0 NEW description,Entity 0 organization,null,\"http://ayb.host/,http://ayb2.host\""
    )?;

    // Test that update_profile with no arguments returns an error
    update_profile(
        config_path,
        &api_keys.get("first").unwrap()[0],
        FIRST_ENTITY_SLUG,
        None,
        None,
        None,
        None,
        None,
        "Error: No fields provided to update. Please specify at least one field to update.",
    )?;

    Ok(())
}
