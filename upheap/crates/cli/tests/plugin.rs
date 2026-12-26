//! What the hook of the plugin in `plugins/upheap` tells a session of Claude Code or Copilot CLI.

mod common;

use std::path::Path;

use anyhow::{Context, Result};
use common::TestServer;
use googletest::prelude::*;
use serde_json::{Value, json};

const HOOK: &str = "plugins/upheap/hooks/session-start.sh";

/// What the hook prints, with `upheap` on the PATH or without, and with these variables set.
async fn start(has_upheap: bool, variables: &[(&str, &str)]) -> Result<String> {
    let home = tempfile::tempdir()?;
    let program = grove_testing::program("upheap");
    let bin = Path::new(&program).parent().context("its folder")?;
    let path = if has_upheap {
        format!("{}:/usr/bin:/bin", bin.display())
    } else {
        "/usr/bin:/bin".to_owned()
    };
    let output = tokio::process::Command::new(grove_testing::repository(HOOK))
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", path)
        .envs(variables.iter().copied())
        .current_dir(home.path())
        .output()
        .await?;
    expect_that!(output.status.code(), some(eq(0)));
    expect_that!(String::from_utf8_lossy(&output.stderr), eq(""));
    Ok(String::from_utf8(output.stdout)?)
}

/// A server, and the token of Ada, who has a heap with a name that JSON must escape.
async fn server_with_a_heap() -> Result<(TestServer, String)> {
    let server = TestServer::start().await?;
    let ada = server.register("ada", "Ada").await?;
    let heap = json!({ "name": r#"The "big" \ move"#, "slug": "move" });
    server.send(&ada, "POST", "/teams/ada/heaps", Some(heap)).await?;
    let token = server.personal_token(&ada).await?;
    Ok((server, token))
}

#[gtest]
#[tokio::test]
async fn a_session_is_told_the_rules_and_the_heaps_in_the_form_its_tool_reads() -> Result<()> {
    // Arrange
    let (server, token) = server_with_a_heap().await?;
    let signed_in = [("UPHEAP_SERVER", server.url.as_str()), ("UPHEAP_TOKEN", &token)];
    let in_copilot = [&signed_in[..], &[("COPILOT_PLUGIN_ROOT", "x")]].concat();

    // Act
    let claude = start(true, &signed_in).await?;
    let copilot: Value = serde_json::from_str(&start(true, &in_copilot).await?)?;

    // Assert
    expect_that!(claude, starts_with("# Upheap"));
    expect_that!(claude, contains_substring("ada/move"));
    expect_that!(claude, contains_substring(r#"The "big" \ move"#));
    expect_that!(copilot["additionalContext"].as_str(), some(eq(claude.as_str())));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_session_is_told_nothing_where_upheap_cannot_be_used_or_an_agent_runs_unattended() -> Result<()> {
    // Arrange
    let (server, token) = server_with_a_heap().await?;
    let signed_in = [("UPHEAP_SERVER", server.url.as_str()), ("UPHEAP_TOKEN", &token)];

    // Act and assert
    expect_that!(start(false, &signed_in).await?, eq(""), "no upheap");
    let refused = [signed_in[0], ("UPHEAP_TOKEN", "uph_unknown")];
    expect_that!(start(true, &refused).await?, eq(""), "a token the server refuses");
    let gone = [("UPHEAP_SERVER", "http://127.0.0.1:1"), signed_in[1]];
    expect_that!(start(true, &gone).await?, eq(""), "no server");
    for variable in ["UPHEAP_RUN", "UPHEAP_REVIEW", "GROVE_EXTENSION"] {
        let unattended = [&signed_in[..], &[(variable, "x")]].concat();
        expect_that!(start(true, &unattended).await?, eq(""), "{variable}");
    }
    Ok(())
}
