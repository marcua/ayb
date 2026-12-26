use crate::utils::browser::BrowserHelpers;
use playwright_rs::{ClickOptions, GotoOptions, Page};
use std::error::Error;
use std::time::Duration;

/// Makes the user's `test.duckdb` public, then checks that the homepage
/// sends them to their profile while logged in, and shows the public
/// database once they've logged out. Logs the user out.
pub async fn test_homepage_flow(
    page: &Page,
    username: &str,
    base_url: &str,
) -> Result<(), Box<dyn Error>> {
    let goto_options = || Some(GotoOptions::new().timeout(Duration::from_millis(5000)));
    let click_options = || Some(ClickOptions::builder().timeout(5000.0).build());

    // Step 1: Make a database public
    page.goto(
        &format!("{base_url}/{username}/test.duckdb"),
        goto_options(),
    )
    .await?;
    page.locator("a[href='#sharing']")
        .first()
        .click(click_options())
        .await?;
    page.locator("button[data-value='read-only']")
        .first()
        .click(click_options())
        .await?;
    page.locator("#update-public-sharing-btn")
        .first()
        .click(click_options())
        .await?;
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Step 2: Logged-in users are redirected to their profile
    page.goto(&format!("{base_url}/"), goto_options()).await?;
    assert_eq!(page.url(), format!("{base_url}/{username}"));

    // Step 3: Logged-out visitors see the homepage and public databases
    page.goto(&format!("{base_url}/log_out"), goto_options())
        .await?;
    page.goto(&format!("{base_url}/"), goto_options()).await?;
    assert_eq!(
        page.title().await?,
        "Create, share, and query databases - ayb"
    );
    BrowserHelpers::screenshot_compare(page, "homepage_logged_out", &[]).await?;

    // Step 4: Public databases link to their database page
    page.locator("#public-databases a:has-text('test.duckdb')")
        .first()
        .click(click_options())
        .await?;
    page.locator("text=is required for query access")
        .first()
        .inner_text()
        .await?;
    assert_eq!(
        page.title().await?,
        format!("Explore {username}/test.duckdb - ayb")
    );

    Ok(())
}
