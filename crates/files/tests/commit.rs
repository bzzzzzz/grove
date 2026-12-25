//! The `commit` setting: an `apply` as one git commit, on repositories made in temp folders.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;
use typed_graph_core::{ApplyOptions, Edit};
use typed_graph_files::{Capture, Hashes, Written, apply, capture};

/// A repository whose own config holds an identity, so nothing of the person's is read or changed.
fn repository() -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    git(dir.path(), &["init", "--quiet"]);
    git(dir.path(), &["config", "user.name", "Committer"]);
    git(dir.path(), &["config", "user.email", "committer@example.com"]);
    git(dir.path(), &["config", "commit.gpgsign", "false"]);
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn put(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

/// The graph's files in `at` (`""` for the root), the settings turning `commit` on, committed once.
fn committed_graph(repo: &Path, at: &str, setting: &str, files: &[(&str, &str)]) {
    let prefix = if at.is_empty() { String::new() } else { format!("{at}/") };
    put(repo, &format!("{prefix}graph.toml"), "format = \"0.1\"\n");
    put(repo, &format!("{prefix}.service/settings/.node.toml"), setting);
    for (path, content) in files {
        put(repo, &format!("{prefix}{path}"), content);
    }
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "--quiet", "-m", "Start"]);
}

const ON: &str = "commit = true\n";

fn edits(value: Value) -> Vec<Edit> {
    serde_json::from_value(value).expect("valid edits")
}

fn run(root: &Path, value: Value, options: &ApplyOptions) -> Written {
    apply(root, &edits(value), options).expect("applied")
}

fn by(author: Option<&str>, reason: Option<&str>) -> ApplyOptions {
    ApplyOptions {
        author: author.map(str::to_owned),
        reason: reason.map(str::to_owned),
        ..Default::default()
    }
}

fn note(under: &str, name: &str, text: &str) -> Value {
    let bytes = base64(text);
    json!({"create": {"under": {"path": under}, "name": name,
        "content": {"mediaType": "text/markdown", "extension": "md", "bytes": bytes}}})
}

fn base64(text: &str) -> String {
    STANDARD.encode(text)
}

fn commits(repo: &Path) -> usize {
    git(repo, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .expect("a number")
}

/// The files the last commit changed, as `status<TAB>path` lines.
fn last_files(repo: &Path) -> Vec<String> {
    git(repo, &["show", "--name-status", "--no-renames", "--format="])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[gtest]
fn create_change_move_and_delete_are_one_commit_of_exactly_those_files() -> Result<()> {
    let repo = repository();
    committed_graph(
        repo.path(),
        "",
        ON,
        &[
            ("keep.md", "keep\n"),
            ("edit.md", "old\n"),
            ("gone.md", "gone\n"),
            ("Old/a.md", "a\n"),
            ("Old/b.md", "b\n"),
        ],
    );

    let written = run(
        repo.path(),
        json!([
            note("", "Notes [draft]", "new\n"),
            {"content": {"path": "edit"}, "blob": {"mediaType": "text/markdown", "extension": "md", "bytes": base64("changed\n")}},
            {"move": {"path": "Old"}, "to": {"path": ""}, "name": "Moved"},
            {"delete": {"path": "gone"}, "subtree": false}
        ]),
        &by(Some("Robot <robot@example.com>"), Some("Tidy the shelf")),
    );

    expect_eq!(written.uncommitted, None);
    expect_eq!(commits(repo.path()), 2);
    let mut files = last_files(repo.path());
    files.sort();
    expect_eq!(
        files,
        vec![
            "A\tMoved/.node.toml",
            "A\tMoved/a.md",
            "A\tMoved/b.md",
            "A\tNotes [draft].md",
            "D\tOld/a.md",
            "D\tOld/b.md",
            "D\tgone.md",
            "M\tedit.md",
        ]
    );
    expect_eq!(
        git(repo.path(), &["status", "--porcelain=v1", "--untracked-files=all"]),
        ""
    );
    expect_eq!(
        git(repo.path(), &["log", "-1", "--format=%s|%an|%ae|%cn"]),
        "Tidy the shelf|Robot|robot@example.com|Committer\n"
    );
    Ok(())
}

#[gtest]
fn other_changes_stay_as_they_were_with_the_graph_below_the_repository_root() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "graph", ON, &[("edit.md", "old\n")]);
    put(repo.path(), "other.txt", "one\n");
    git(repo.path(), &["add", "other.txt"]);
    git(repo.path(), &["commit", "--quiet", "-m", "Other"]);
    put(repo.path(), "other.txt", "two\n");
    put(repo.path(), "staged.txt", "staged\n");
    git(repo.path(), &["add", "staged.txt"]);
    put(repo.path(), "loose.txt", "loose\n");
    let before = git(repo.path(), &["status", "--porcelain=v1", "--untracked-files=all"]);

    let written = run(
        &repo.path().join("graph"),
        json!([note("", "Fresh", "fresh\n")]),
        &by(None, None),
    );

    expect_eq!(written.uncommitted, None);
    expect_eq!(last_files(repo.path()), vec!["A\tgraph/Fresh.md"]);
    expect_eq!(
        git(repo.path(), &["status", "--porcelain=v1", "--untracked-files=all"]),
        before
    );
    Ok(())
}

#[gtest]
fn an_empty_folder_makes_no_commit_and_takes_nothing_else_along() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "", ON, &[]);
    put(repo.path(), ".staged", "staged\n");
    git(repo.path(), &["add", ".staged"]);

    let written = run(
        repo.path(),
        json!([{"create": {"under": {"path": ""}, "name": "Empty"}}]),
        &by(None, None),
    );

    expect_eq!(repo.path().join("Empty").is_dir(), true);
    expect_eq!(written.uncommitted, None);
    expect_eq!(commits(repo.path()), 1);
    expect_eq!(git(repo.path(), &["status", "--porcelain=v1"]), "A  .staged\n");
    Ok(())
}

#[gtest]
fn a_file_with_no_extension_that_becomes_a_folder_and_back_is_committed_both_times() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "", ON, &[("LICENSE", "text\n")]);

    let folder = run(repo.path(), json!([note("LICENSE", "Why", "why\n")]), &by(None, None));
    let as_folder = last_files(repo.path());
    let file = run(
        repo.path(),
        json!([{"delete": {"path": "LICENSE/Why"}}]),
        &by(None, None),
    );

    expect_eq!(folder.uncommitted, None);
    expect_eq!(as_folder, vec!["D\tLICENSE", "A\tLICENSE/LICENSE", "A\tLICENSE/Why.md"]);
    expect_eq!(file.uncommitted, None);
    expect_eq!(
        last_files(repo.path()),
        vec!["A\tLICENSE", "D\tLICENSE/LICENSE", "D\tLICENSE/Why.md"]
    );
    expect_eq!(git(repo.path(), &["status", "--porcelain=v1"]), "");
    Ok(())
}

#[gtest]
fn a_commit_without_a_reason_says_how_many_records_changed() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "", ON, &[("gone.md", "gone\n")]);

    run(repo.path(), json!([note("", "One", "1\n")]), &by(None, None));
    let one = git(repo.path(), &["log", "-1", "--format=%s"]);
    run(
        repo.path(),
        json!([note("", "Two", "2\n"), note("", "Three", "3\n"), {"delete": {"path": "gone"}, "subtree": false}]),
        &by(Some("Robot"), None),
    );

    expect_eq!(one, "Change 1 record\n");
    expect_eq!(
        git(repo.path(), &["log", "-1", "--format=%s|%an|%ae"]),
        "Change 3 records|Robot|\n"
    );
    Ok(())
}

#[gtest]
fn no_commit_when_the_setting_is_off_or_missing_a_dry_run_or_nothing_changes() -> Result<()> {
    let off = repository();
    committed_graph(off.path(), "", "commit = false\n", &[]);
    let missing = repository();
    committed_graph(missing.path(), "", "links = [\"markdown\"]\n", &[]);
    let on = repository();
    committed_graph(on.path(), "", ON, &[]);

    run(off.path(), json!([note("", "A", "a\n")]), &by(None, None));
    run(missing.path(), json!([note("", "A", "a\n")]), &by(None, None));
    let dry = ApplyOptions {
        dry_run: true,
        ..Default::default()
    };
    run(on.path(), json!([note("", "A", "a\n")]), &dry);
    run(on.path(), json!([]), &by(None, None));

    expect_eq!(commits(off.path()), 1);
    expect_eq!(commits(missing.path()), 1);
    expect_eq!(commits(on.path()), 1);
    Ok(())
}

#[gtest]
fn only_ignored_files_make_no_commit_and_no_warning() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "", ON, &[(".gitignore", "*.log\n")]);
    let bytes = base64("x\n");

    let written = run(
        repo.path(),
        json!([{"create": {"under": {"path": ""}, "name": "x",
            "content": {"mediaType": "text/plain", "extension": "log", "bytes": bytes}}}]),
        &by(None, None),
    );

    expect_eq!(written.uncommitted, None);
    expect_eq!(commits(repo.path()), 1);
    expect_eq!(repo.path().join("x.log").exists(), true);
    Ok(())
}

#[gtest]
fn outside_a_repository_the_files_stay_written_and_the_reason_is_given() -> Result<()> {
    let dir = TempDir::new().expect("a temp dir");
    put(dir.path(), "graph.toml", "format = \"0.1\"\n");
    put(dir.path(), ".service/settings/.node.toml", ON);

    let written = run(dir.path(), json!([note("", "A", "a\n")]), &by(None, None));

    expect_eq!(dir.path().join("A.md").exists(), true);
    expect_that!(written.uncommitted, some(contains_substring("not a git repository")));
    Ok(())
}

#[cfg(unix)]
#[gtest]
fn a_refusing_hook_leaves_the_files_written_and_its_words_are_the_reason() -> Result<()> {
    let repo = repository();
    committed_graph(repo.path(), "", ON, &[]);
    let hook = repo.path().join(".git/hooks/pre-commit");
    put(
        repo.path(),
        ".git/hooks/pre-commit",
        "#!/bin/sh\necho 'not today' >&2\nexit 1\n",
    );
    make_executable(&hook);

    let written = run(repo.path(), json!([note("", "A", "a\n")]), &by(None, None));

    expect_eq!(repo.path().join("A.md").exists(), true);
    expect_that!(written.uncommitted, some(contains_substring("not today")));
    expect_eq!(git(repo.path(), &["diff", "--cached", "--name-only"]), "");
    expect_eq!(commits(repo.path()), 1);
    Ok(())
}

#[gtest]
fn a_capture_is_committed_once_it_is_filed() {
    let repo = repository();
    committed_graph(
        repo.path(),
        "",
        ON,
        &[
            (".tree.toml", "[fields]\ndescription = { kind = \"text\" }\n"),
            ("Books/a.md", "a"),
            ("scan.pdf", "a scan"),
        ],
    );
    let log = || git(repo.path(), &["log", "--format=%s", "--name-only", "-1"]);

    let scan = Capture::Path(repo.path().join("scan.pdf"));
    capture(repo.path(), &scan, Some("a note"), false, &mut Hashes::default()).expect("captured");
    let before = log();
    let filing = edits(json!([{"move": {"path": "Inbox/scan.pdf"}, "to": {"path": "Books"}}]));
    let filed = apply(repo.path(), &filing, &ApplyOptions::default()).expect("applied");

    expect_that!(before, starts_with("Start"));
    expect_eq!(filed.uncommitted, None);
    expect_that!(log(), contains_substring("Books/scan.pdf\nBooks/scan.pdf.toml"));
}

/// Makes the file a program that can be run. A process of its own writes a copy in its place: a file this process has
/// open for writing is also open in what other tests start meanwhile, and Linux runs no file that is.
fn make_executable(path: &std::path::Path) {
    let done = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "cp \"$0\" \"$0.new\" && chmod 755 \"$0.new\" && mv \"$0.new\" \"$0\"",
        ])
        .arg(path)
        .status();
    assert!(done.expect("sh runs").success(), "a program");
}
