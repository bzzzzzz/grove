//! `apply` writing declarations to a `.tree.toml`.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use typed_graph_core::{Applied, ApplyOptions, Edit};
use typed_graph_files::{ApplyError, apply};

const TREE: &str = "# the schema\n[type.note] # a note\ncontent = \"blob\" # kept\n\n[type.note.fields.due]\n# when\nkind = \"date\"\n";

fn graph(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    put(dir.path(), "graph.toml", "format = \"0.1\"\n# the graph\n");
    for (path, content) in files {
        put(dir.path(), path, content);
    }
    dir
}

fn put(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

fn read(dir: &TempDir, path: &str) -> String {
    fs::read_to_string(dir.path().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn run(dir: &TempDir, edits: Value) -> std::result::Result<Applied, ApplyError> {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("valid edits");
    apply(dir.path(), &edits, &ApplyOptions::default()).map(|written| written.applied)
}

fn at(path: &str) -> Value {
    json!({"path": path})
}

fn code(result: std::result::Result<Applied, ApplyError>) -> Option<String> {
    match result {
        Err(ApplyError::Refused(refusal)) => Some(refusal.code.to_owned()),
        _ => None,
    }
}

#[gtest]
fn an_existing_file_is_edited_in_place() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", TREE)]);

    run(
        &dir,
        json!([{"set": at("Shelf"), "field": "declares.types.note.description", "value": "x"}]),
    )
    .or_fail()?;

    expect_eq!(
        read(&dir, "Shelf/.tree.toml"),
        "# the schema\n[type.note] # a note\ncontent = \"blob\" # kept\ndescription = \"x\"\n\n\
         [type.note.fields.due]\n# when\nkind = \"date\"\n"
    );
    Ok(())
}

#[gtest]
fn a_new_file_is_canonical_and_a_file_given_declarations_becomes_a_folder() -> Result<()> {
    let dir = graph(&[("Task.md", "+++\ntitle = \"T\"\n+++\ntext\n"), ("Task.md.toml", "")]);
    fs::remove_file(dir.path().join("Task.md.toml")).or_fail()?;

    run(
        &dir,
        json!([{"set": at("Task"), "field": "declares.types.t", "value": {"content": "none"}}]),
    )
    .or_fail()?;

    expect_eq!(read(&dir, "Task/.tree.toml"), "[type.t]\ncontent = \"none\"\n");
    expect_eq!(read(&dir, "Task/Task.md"), "+++\ntitle = \"T\"\n+++\ntext\n");
    expect_that!(dir.path().join("Task.md").exists(), eq(false));
    Ok(())
}

#[gtest]
fn a_folder_with_declarations_stays_a_folder_when_its_last_child_goes() -> Result<()> {
    let dir = graph(&[("Doc/Doc.md", "text\n"), ("Doc/Child.md", "c\n")]);
    run(
        &dir,
        json!([{"set": at("Doc"), "field": "declares.types.t", "value": {}}]),
    )
    .or_fail()?;

    run(&dir, json!([{"delete": at("Doc/Child")}])).or_fail()?;

    expect_that!(dir.path().join("Doc/.tree.toml").exists(), eq(true));
    expect_that!(dir.path().join("Doc/Doc.md").exists(), eq(true));
    Ok(())
}

#[gtest]
fn clearing_everything_removes_the_file() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", TREE)]);

    run(&dir, json!([{"unset": at("Shelf"), "field": "declares"}])).or_fail()?;

    expect_that!(dir.path().join("Shelf/.tree.toml").exists(), eq(false));
    Ok(())
}

#[gtest]
fn the_root_has_its_file_beside_graph_toml_and_graph_toml_stays() -> Result<()> {
    let dir = graph(&[]);

    run(
        &dir,
        json!([{"set": at(""), "field": "declares.fields.z", "value": {"kind": "text"}}]),
    )
    .or_fail()?;

    expect_eq!(read(&dir, ".tree.toml"), "[fields]\nz = { kind = \"text\" }\n");
    expect_eq!(read(&dir, "graph.toml"), "format = \"0.1\"\n# the graph\n");
    Ok(())
}

#[gtest]
fn metadata_stays_byte_for_byte_when_only_declarations_change() -> Result<()> {
    let node = "# mine\ntitle = \"Shelf\"   # kept\n";
    let sidecar = "# side\ntitle = \"S\"\n";
    let dir = graph(&[
        ("Shelf/.node.toml", node),
        ("Shelf/.tree.toml", TREE),
        ("Scan/Scan.pdf", "pdf"),
        ("Scan/.node.toml", sidecar),
    ]);

    run(
        &dir,
        json!([
            {"set": at("Shelf"), "field": "declares.types.note.description", "value": "x"},
            {"set": at("Scan"), "field": "declares.types.t", "value": {}},
        ]),
    )
    .or_fail()?;

    expect_eq!(read(&dir, "Shelf/.node.toml"), node);
    expect_eq!(read(&dir, "Scan/.node.toml"), sidecar);
    Ok(())
}

#[gtest]
fn a_file_that_is_not_toml_refuses_declarations_but_not_other_edits() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", "[type.note\n")]);

    let refused = run(
        &dir,
        json!([{"set": at("Shelf"), "field": "declares.types.t", "value": {}}]),
    );
    let other = run(&dir, json!([{"set": at("Shelf"), "field": "title", "value": "S"}]));

    expect_eq!(code(refused), Some("files.invalid_metadata".to_owned()));
    expect_that!(other.is_ok(), eq(true));
    expect_eq!(read(&dir, "Shelf/.tree.toml"), "[type.note\n");
    Ok(())
}

#[gtest]
fn a_match_entry_that_is_not_read_refuses_a_change_to_match_only() -> Result<()> {
    let tree = "[[rules.match]]\npattern = \"a/*\"\n\n[[rules.match]]\npattern = \"b/*\"\ntype = \"container\"\n";
    let dir = graph(&[("Shelf/.tree.toml", tree)]);

    let refused = run(
        &dir,
        json!([{"add": at("Shelf"), "field": "declares.rules.match",
        "value": {"pattern": "c/*", "type": "container"}}]),
    );
    let other = run(
        &dir,
        json!([{"set": at("Shelf"), "field": "declares.rules.children", "value": "container"}]),
    );

    expect_eq!(code(refused), Some("files.invalid_metadata".to_owned()));
    expect_that!(other.is_ok(), eq(true));
    Ok(())
}

#[gtest]
fn a_moved_folder_has_its_own_file_edited_in_the_new_place() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", TREE), ("Other/x.md", "x\n")]);

    run(
        &dir,
        json!([
            {"move": at("Shelf"), "to": at("Other"), "name": "Moved"},
            {"set": at("Other/Moved"), "field": "declares.types.note.description", "value": "x"},
        ]),
    )
    .or_fail()?;

    expect_that!(
        read(&dir, "Other/Moved/.tree.toml"),
        contains_substring("description = \"x\"\n")
    );
    expect_that!(read(&dir, "Other/Moved/.tree.toml"), starts_with("# the schema\n"));
    expect_that!(dir.path().join("Shelf").exists(), eq(false));
    Ok(())
}

#[gtest]
fn a_copy_given_other_declarations_has_the_original_edited_and_the_original_is_kept() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", TREE)]);

    run(
        &dir,
        json!([
            {"copy": at("Shelf"), "to": at(""), "name": "Copy"},
            {"set": at("Copy"), "field": "declares.types.note.description", "value": "x"},
        ]),
    )
    .or_fail()?;

    expect_eq!(read(&dir, "Shelf/.tree.toml"), TREE);
    expect_that!(
        read(&dir, "Copy/.tree.toml"),
        starts_with("# the schema\n[type.note] # a note\n")
    );
    expect_that!(read(&dir, "Copy/.tree.toml"), contains_substring("description = \"x\""));
    Ok(())
}

#[gtest]
fn a_dry_run_writes_nothing() -> Result<()> {
    let dir = graph(&[("Shelf/.tree.toml", TREE)]);
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"set": at("Shelf"), "field": "declares.types.note.description", "value": "x"}]))
    .or_fail()?;

    apply(
        dir.path(),
        &edits,
        &ApplyOptions {
            dry_run: true,
            ..Default::default()
        },
    )
    .or_fail()?;

    expect_eq!(read(&dir, "Shelf/.tree.toml"), TREE);
    Ok(())
}

#[gtest]
fn clearing_everything_keeps_a_file_that_holds_what_was_not_read() -> Result<()> {
    let dir = graph(&[(
        "Shelf/.tree.toml",
        "[fields]\na = { kind = \"text\" }\nb = { kind = \"txet\" } # a typo\n",
    )]);

    run(&dir, json!([{"unset": at("Shelf"), "field": "declares"}])).or_fail()?;

    expect_eq!(
        read(&dir, "Shelf/.tree.toml"),
        "[fields]\nb = { kind = \"txet\" } # a typo\n"
    );
    Ok(())
}
