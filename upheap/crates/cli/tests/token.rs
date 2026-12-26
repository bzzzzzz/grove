//! `UPHEAP_TOKEN`: a personal token every command uses instead of the keychain, and what a refused one says.

mod common;

use anyhow::{Context, Result};
use common::{HEAP, OtherServer, Outcome, TestCli, TestServer, TestUser};
use googletest::prelude::*;
use serde_json::{Value, json};

const HINT: &str = "hint: make a new token on the web app's Account page (`grove upheap open` opens it), and set \
                    UPHEAP_TOKEN to it\n";

/// A machine with no local token and no config directory, whose environment holds `token`.
fn machine_with(server: &TestServer, token: &str) -> Result<TestCli> {
    let mut cli = TestCli::new(server)?;
    cli.env.token = Some(token.to_owned());
    cli.env.heap = Some(HEAP.to_owned());
    cli.env.config_dir = None;
    Ok(cli)
}

async fn make_token(server: &TestServer, user: &TestUser, expires_in: &str) -> Result<(String, String)> {
    let made = server
        .send(
            user,
            "POST",
            "/me/personal-tokens",
            Some(json!({ "name": "ci", "expires_in": expires_in })),
        )
        .await?;
    Ok((
        made["secret"].as_str().context("secret")?.to_owned(),
        made["token"]["id"].as_str().context("id")?.to_owned(),
    ))
}

/// A new server with Ada, and [`machine_with`] a token of Ada's that expires in `expires_in`. Returns the token's ID
/// too.
async fn with_personal_token(expires_in: &str) -> Result<(TestServer, TestUser, TestCli, String)> {
    let server = TestServer::start().await?;
    let ada = server.register("ada", "Ada").await?;
    let (secret, id) = make_token(&server, &ada, expires_in).await?;
    let cli = machine_with(&server, &secret)?;
    Ok((server, ada, cli, id))
}

/// A new server with Ada, and [`machine_with`] a `token` the server never made.
async fn with_unknown_token(token: &str) -> Result<(TestServer, TestCli)> {
    let server = TestServer::start().await?;
    server.register("ada", "Ada").await?;
    let cli = machine_with(&server, token)?;
    Ok((server, cli))
}

/// [`machine_with`] a token whose environment names no server.
async fn with_a_token_and_no_server() -> Result<(TestServer, TestCli)> {
    let server = TestServer::start().await?;
    let mut cli = machine_with(&server, "uph_unknown")?;
    cli.env.server = None;
    Ok((server, cli))
}

/// Checks that the server refused the token, and that the CLI said `why` and what to do.
fn expect_token_refused(refused: &Outcome, why: &str) {
    expect_that!(refused.exited(6), eq(true), "{why}");
    expect_that!(
        refused.stderr,
        eq(&format!(
            "error: the server refused the token in UPHEAP_TOKEN: {why}\n{HINT}"
        ))
    );
}

#[gtest]
#[tokio::test]
async fn a_personal_token_adds_an_item_with_no_keychain_and_no_config_directory() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_personal_token("90_days").await?;

    // Act
    let added = cli.run(&["item", "add", "Rotate the certs"]).await;

    // Assert
    expect_that!(added.exited(0), eq(true));
    expect_that!(added.stderr, eq(""));
    let items = server
        .send(&ada, "GET", "/teams/ada/heaps/personal/items", None)
        .await?;
    expect_that!(items["ranked"][0]["item"]["title"], eq(&json!("Rotate the certs")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_revoked_token_exits_6_and_says_so() -> Result<()> {
    // Arrange
    let (server, ada, cli, id) = with_personal_token("90_days").await?;
    server
        .send(&ada, "DELETE", &format!("/me/personal-tokens/{id}"), None)
        .await?;

    // Act
    let added = cli.run(&["item", "add", "Rotate the certs"]).await;

    // Assert
    expect_token_refused(&added, "it was revoked");
    expect_that!(added.stdout, eq(""));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_expired_token_exits_6_and_says_so() -> Result<()> {
    // Arrange
    let (server, _ada, cli, _) = with_personal_token("30_days").await?;
    server.advance(domain::Duration::from_days(31));

    // Act
    let listed = cli.run(&["item", "list"]).await;

    // Assert
    expect_token_refused(&listed, "it has expired");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_token_the_server_does_not_know_exits_6_and_json_keeps_the_problem_body() -> Result<()> {
    // Arrange
    let (_server, cli) = with_unknown_token("not a token").await?;

    // Act
    let listed = cli.run(&["item", "list"]).await;
    let json = cli.run(&["item", "list", "--json"]).await;

    // Assert
    expect_token_refused(&listed, "it isn't a token this server knows");
    expect_that!(json.exited(6), eq(true));
    let problem: Value = serde_json::from_str(&json.stderr)?;
    expect_that!(problem["code"], eq(&json!("unauthenticated")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn in_a_run_the_hint_says_that_it_is_over() -> Result<()> {
    // Arrange
    let (_server, mut cli) = with_unknown_token("uph_unknown").await?;
    cli.env.run = Some("7a1f9c2e-0d0b-4f5e-9a39-6c1e5d2b8f40".to_owned());

    // Act
    let listed = cli.run(&["item", "list"]).await;

    // Assert
    expect_that!(listed.exited(6), eq(true));
    expect_that!(
        listed.stderr,
        ends_with("hint: this run is over: stop, and don't try again\n")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn with_a_token_and_no_server_the_setup_error_comes_first() -> Result<()> {
    // Arrange
    let (_server, cli) = with_a_token_and_no_server().await?;

    // Act
    let listed = cli.run(&["item", "list"]).await;

    // Assert
    expect_that!(listed.exited(2), eq(true));
    expect_that!(listed.stderr, contains_substring("set UPHEAP_SERVER"));
    Ok(())
}

/// Checks that a command sent to another server with a flag is refused before the request, and returns what it said.
async fn expect_other_server_refused(cli: &TestCli) -> Result<Outcome> {
    let other = OtherServer::listen()?;
    let listed = cli.run(&["item", "list", "--server", &other.url]).await;
    expect_that!(listed.exited(2), eq(true));
    expect_that!(other.was_reached(), eq(false));
    Ok(listed)
}

#[gtest]
#[tokio::test]
async fn the_token_never_goes_to_another_server_named_by_flag() -> Result<()> {
    // Arrange
    let (_server, _ada, cli, _) = with_personal_token("90_days").await?;

    // Act
    let listed = expect_other_server_refused(&cli).await?;

    // Assert
    expect_that!(
        listed.stderr,
        contains_substring("isn't the server UPHEAP_TOKEN is for")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_flag_naming_the_tokens_own_server_is_fine() -> Result<()> {
    // Arrange
    let (server, _ada, cli, _) = with_personal_token("90_days").await?;

    // Act
    let listed = cli
        .run(&["item", "list", "--server", &format!("{}/", server.url)])
        .await;

    // Assert
    expect_that!(listed.exited(0), eq(true));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn with_a_token_and_no_server_set_a_flag_is_refused() -> Result<()> {
    // Arrange
    let (_server, cli) = with_a_token_and_no_server().await?;

    // Act, assert
    expect_other_server_refused(&cli).await?;
    Ok(())
}

#[gtest]
#[tokio::test]
async fn with_no_token_the_error_says_how_to_get_one() -> Result<()> {
    // Arrange
    let server = TestServer::start().await?;
    server.register("ada", "Ada").await?;
    let mut cli = TestCli::new(&server)?;
    cli.env.heap = Some(HEAP.to_owned());

    // Act
    let listed = cli.run(&["item", "list"]).await;

    // Assert
    expect_that!(listed.exited(4), eq(true));
    expect_that!(listed.stdout, eq(""));
    expect_that!(listed.stderr, starts_with("error: no token for "));
    expect_that!(listed.stderr, contains_substring("grove upheap open"));
    expect_that!(listed.stderr, contains_substring("UPHEAP_TOKEN"));
    Ok(())
}
