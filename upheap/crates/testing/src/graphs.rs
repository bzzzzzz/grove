use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

/// Runs `grove` in `folder` and returns what it printed.
fn run(folder: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(grove_testing::program("grove"))
        .args(args)
        .current_dir(folder)
        .output()
        .context("grove runs")?;
    ensure!(
        output.status.success(),
        "grove {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

/// An empty graph in a new folder, which is gone when it is dropped.
pub fn new_graph() -> Result<tempfile::TempDir> {
    let folder = tempfile::tempdir()?;
    run(folder.path(), &["init", "."])?;
    Ok(folder)
}

/// Fails when `grove check` finds a problem in the graph `folder`.
pub fn ensure_no_problems(folder: &Path) -> Result<()> {
    let checked: Value = serde_json::from_slice(&run(folder, &["--graph", ".", "check", ""])?)?;
    let problems = &checked["problems"];
    ensure!(
        problems.as_array().is_some_and(Vec::is_empty),
        "grove check finds problems in the graph: {problems}"
    );
    Ok(())
}
