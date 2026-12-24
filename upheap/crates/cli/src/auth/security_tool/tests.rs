use std::path::Path;

use googletest::prelude::*;

use super::*;

/// A stand-in for `security`: a script that adds its arguments to a file beside it, prints `stdout`, and exits with `code`. Run through `sh`, so no test starts a file another one is still writing.
fn stand_in(dir: &Path, stdout: &str, code: i32) -> googletest::Result<SecurityTool> {
    let script = dir.join("security.sh");
    std::fs::write(
        &script,
        format!(
            "printf '%s\\n' \"$@\" >> '{dir}/args'\nprintf '%s' '{stdout}'\necho 'it went wrong' >&2\nexit {code}\n",
            dir = dir.display()
        ),
    )?;
    Ok(SecurityTool {
        program: "/bin/sh".into(),
        leading: vec![script.into_os_string()],
    })
}

fn read(dir: &Path, name: &str) -> googletest::Result<String> {
    Ok(std::fs::read_to_string(dir.join(name))?)
}

#[gtest]
fn find_asks_for_the_entry_and_returns_what_the_tool_prints() -> googletest::Result<()> {
    // Arrange
    let dir = tempfile::tempdir()?;
    let tool = stand_in(dir.path(), "{\"a\":1}\n", 0)?;

    // Act
    let found = tool.find("upheap", "https://up.example.com");

    // Assert
    expect_that!(found, ok(some(eq("{\"a\":1}"))));
    expect_that!(
        read(dir.path(), "args")?,
        eq("find-generic-password\n-s\nupheap\n-a\nhttps://up.example.com\n-w\n")
    );
    Ok(())
}

#[gtest]
fn an_entry_that_is_not_there_is_none() -> googletest::Result<()> {
    // Arrange
    let dir = tempfile::tempdir()?;
    let tool = stand_in(dir.path(), "", 44)?;

    // Act
    let found = tool.find("upheap", "https://up.example.com");

    // Assert
    expect_that!(found, ok(none()));
    Ok(())
}

#[gtest]
fn a_failure_carries_the_exit_code_and_what_the_tool_said() -> googletest::Result<()> {
    // Arrange
    let dir = tempfile::tempdir()?;
    let tool = stand_in(dir.path(), "", 51)?;

    // Act
    let found = tool.find("upheap", "https://up.example.com");

    // Assert
    expect_that!(
        found.map_err(|err| err.to_string()),
        err(eq(
            "`security find-generic-password` failed with exit code 51: it went wrong"
        ))
    );
    Ok(())
}

#[gtest]
fn a_tool_that_is_not_there_is_an_error() {
    // Arrange
    let tool = SecurityTool {
        program: "/no/such/security".into(),
        leading: Vec::new(),
    };

    // Act
    let found = tool.find("upheap", "https://up.example.com");

    // Assert
    expect_that!(found, err(matches_pattern!(SecurityToolError::Start { .. })));
}
