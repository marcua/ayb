use assert_cmd::assert::OutputAssertExt;
use ayb::server::snapshots::models::ListSnapshotResult;
use chrono::DateTime;
use predicates::prelude::*;
use regex::Regex;
use std::process::Command;

// ayb_assert_cmd!("value1", value2; {
//     "ENV_VAR" => env_value
// })
#[macro_export]
macro_rules! ayb_assert_cmd {
    ($($value:expr),+; { $($env_left:literal => $env_right:expr),* $(,)? }) => {
        assert_cmd::assert::OutputAssertExt::assert(
            std::process::Command::new(env!("CARGO_BIN_EXE_ayb"))
                .args([$($value,)*])
                $(.env($env_left, $env_right))*
                .output()
                .expect("failed to execute ayb command")
        )
        .success()
    }
}

pub fn create_database(
    config: &str,
    api_key: &str,
    database: &str,
    db_type: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "create_database", database, db_type; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

pub fn query(
    config: &str,
    api_key: &str,
    query: &str,
    database: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "query", database, "--format", format, query; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(predicate::str::contains(result));
    Ok(())
}

pub fn query_no_api_token(
    config: &str,
    query: &str,
    database: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "query", database, "--format", format, query; {});

    cmd.stdout(predicate::str::contains(result));
    Ok(())
}

pub fn set_default_url(
    config: &str,
    server_url: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "set_default_url", server_url; {});

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

pub fn register(
    config: &str,
    server_url: &str,
    slug: &str,
    email: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "register", slug, email; {
        "AYB_CLIENT_CONFIG_FILE" => config,
        "AYB_SERVER_URL" => server_url,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

/// Creation timestamps differ on every run, so check that each one is
/// recent and replace it with `<created_at>`.
fn mask_created_at(output: &str) -> Result<String, Box<dyn std::error::Error>> {
    let timestamp = Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z")?;
    for created_at in timestamp.find_iter(output) {
        let age = chrono::Utc::now() - created_at.as_str().parse::<DateTime<chrono::Utc>>()?;
        assert!(
            age >= chrono::Duration::zero() && age < chrono::Duration::hours(1),
            "Unexpected creation timestamp: {}",
            created_at.as_str()
        );
    }
    Ok(timestamp.replace_all(output, "<created_at>").into_owned())
}

pub fn list_databases(
    config: &str,
    api_key: &str,
    entity: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "list", entity, "--format", format; {
        "AYB_API_TOKEN" => api_key,
    });

    assert_eq!(
        mask_created_at(std::str::from_utf8(&cmd.get_output().stdout)?)?,
        format!("{result}\n")
    );
    Ok(())
}

/// Like `list_databases`, but without an API token. Uses an explicit
/// `--url` and a caller-provided config path (which can point to a
/// nonexistent / temp file) so the CLI doesn't pick up any cached
/// authentication for this server URL.
pub fn list_databases_no_auth(
    config: &str,
    server_url: &str,
    entity: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!(
        "client", "--config", config, "--url", server_url,
        "list", entity, "--format", format; {}
    );

    assert_eq!(
        mask_created_at(std::str::from_utf8(&cmd.get_output().stdout)?)?,
        format!("{result}\n")
    );
    Ok(())
}

pub fn list_snapshots(
    config: &str,
    api_key: &str,
    database: &str,
    format: &str,
) -> Result<Vec<ListSnapshotResult>, Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "list_snapshots", database, "--format", format; {
        "AYB_API_TOKEN" => api_key,
    });
    let output = std::str::from_utf8(&cmd.get_output().stdout)?;
    let mut output_lines = output.lines().collect::<Vec<&str>>();

    // A database with no snapshots prints "No snapshots for <db>" rather
    // than a header row. Treat that as an empty list so callers polling
    // for the first snapshot (e.g. wait_for_snapshot_count) don't panic on
    // the no-snapshot window.
    if output_lines.is_empty() || output_lines[0].starts_with("No snapshots for") {
        return Ok(vec![]);
    }

    assert_eq!(
        output_lines[0], "Name,Last modified",
        "first result line should be a header row"
    );
    let re = Regex::new(r"([a-f0-9]{64}),(\d{4,5}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?\+00:00)")
        .unwrap();
    let mut snapshots = Vec::new();
    for line in &mut output_lines[1..] {
        let capture = re
            .captures(line)
            .expect("resulting line should be a snapshot record");
        snapshots.push(ListSnapshotResult {
            snapshot_id: capture
                .get(1)
                .expect("snapshot line should have a hash/id")
                .as_str()
                .to_string(),
            last_modified_at: DateTime::parse_from_rfc3339(
                capture
                    .get(2)
                    .expect("snapshot line should have a datetime")
                    .into(),
            )
            .expect("datetime should be in ISO format")
            .into(),
        })
    }

    Ok(snapshots)
}

pub fn list_snapshots_match_output(
    config: &str,
    api_key: &str,
    database: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "list_snapshots", database, "--format", format; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(predicate::str::is_match(format!("{result}\n")).unwrap());
    Ok(())
}

pub fn restore_snapshot(
    config: &str,
    api_key: &str,
    database: &str,
    snapshot_id: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "restore_snapshot", database, snapshot_id; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

pub fn profile(
    config: &str,
    api_key: &str,
    entity: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "profile", entity, "--format", format; {
        "AYB_API_TOKEN" => api_key,
    });

    assert_eq!(
        mask_created_at(std::str::from_utf8(&cmd.get_output().stdout)?)?,
        format!("{result}\n")
    );
    Ok(())
}

pub fn update_profile(
    config: &str,
    api_key: &str,
    entity: &str,
    display_name: Option<&str>,
    description: Option<&str>,
    organization: Option<&str>,
    location: Option<&str>,
    links: Option<Vec<&str>>,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ayb"));
    cmd.args(["client", "--config", config, "update_profile", entity])
        .env("AYB_API_TOKEN", api_key);

    if let Some(display_name) = display_name {
        cmd.arg("--display_name").arg(display_name);
    }

    if let Some(description) = description {
        cmd.arg("--description").arg(description);
    }

    if let Some(organization) = organization {
        cmd.arg("--organization").arg(organization);
    }

    if let Some(location) = location {
        cmd.arg("--location").arg(location);
    }

    if let Some(links) = links {
        cmd.arg("--links").arg(links.join(","));
    }

    cmd.assert().success().stdout(format!("{result}\n"));
    Ok(())
}

pub fn update_database(
    config: &str,
    api_key: &str,
    database: &str,
    public_sharing_level: Option<&str>,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ayb"));
    cmd.args(["client", "--config", config, "update_database", database])
        .env("AYB_API_TOKEN", api_key);

    if let Some(level) = public_sharing_level {
        cmd.arg("--public_sharing_level").arg(level);
        cmd.assert().success().stdout(format!("{result}\n"));
    } else {
        cmd.assert()
            .failure()
            .stderr(predicates::str::contains(result));
    }
    Ok(())
}

pub fn share(
    config: &str,
    api_key: &str,
    database: &str,
    entity: &str,
    sharing_level: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "share", database, entity, sharing_level; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

pub fn database_details(
    config: &str,
    api_key: &str,
    database: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "database_details", database; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(predicate::str::contains(result));
    Ok(())
}

/// Like `database_details`, but without an API token. See
/// [`list_databases_no_auth`] for the config / URL conventions.
pub fn database_details_no_auth(
    config: &str,
    server_url: &str,
    database: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!(
        "client", "--config", config, "--url", server_url,
        "database_details", database; {}
    );

    cmd.stdout(predicate::str::contains(result));
    Ok(())
}

pub fn list_database_permissions(
    config: &str,
    api_key: &str,
    database: &str,
    format: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "list_database_permissions", database, "--format", format; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}

/// List tokens and return the short tokens as a Vec for assertions
pub fn list_tokens(config: &str, api_key: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_ayb"))
        .args([
            "client",
            "--config",
            config,
            "list_tokens",
            "--format",
            "csv",
        ])
        .env("AYB_API_TOKEN", api_key)
        .output()?;

    let stdout = String::from_utf8(output.stdout)?;
    // Parse CSV response to extract short tokens
    // First column is "Short token", skip header row
    let short_tokens: Vec<String> = stdout
        .lines()
        .skip(1) // Skip header row
        .filter_map(|line| {
            // First column is the short token
            line.split(',').next().map(String::from)
        })
        .collect();
    Ok(short_tokens)
}

pub fn revoke_token(
    config: &str,
    api_key: &str,
    short_token: &str,
    result: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = ayb_assert_cmd!("client", "--config", config, "revoke_token", short_token; {
        "AYB_API_TOKEN" => api_key,
    });

    cmd.stdout(format!("{result}\n"));
    Ok(())
}
