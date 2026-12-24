//! `apply` on graph folders: what is written, in what form, and how an interrupted one is finished.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use typed_graph_core::{Applied, ApplyOptions, ApplyRefusal, Edit, Graph, Ref, Writer};
use typed_graph_files::{ApplyError, WriteError, apply, read_graph, recover};

const DECLARATIONS: &str = "\
[fields]
code = { kind = \"text\" }
tags = { kind = \"text\", many = true }
steps = { kind = \"text\", many = true, ordered = true }
price = { kind = \"number\" }
signed = { kind = \"date\" }

[type.thing.fields]
tags = { kind = \"text\", many = true }
steps = { kind = \"text\", many = true, ordered = true }
price = { kind = \"number\" }
";

/// A graph folder holding the given files, declaring a type `thing`.
fn graph(files: &[(&str, &[u8])]) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    put(dir.path(), "graph.toml", b"format = \"0.1\"\n");
    put(dir.path(), ".tree.toml", DECLARATIONS.as_bytes());
    for (path, content) in files {
        put(dir.path(), path, content);
    }
    dir
}

fn put(root: &Path, path: &str, content: &[u8]) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path} should be readable: {e}"))
}

fn exists(root: &Path, path: &str) -> bool {
    root.join(path).exists()
}

fn edits(value: Value) -> Vec<Edit> {
    serde_json::from_value(value).expect("valid edits")
}

fn run(dir: &TempDir, value: Value) -> std::result::Result<Applied, ApplyError> {
    apply(dir.path(), &edits(value), &ApplyOptions::default()).map(|written| written.applied)
}

fn path(p: &str) -> Value {
    json!({"path": p})
}

/// Every file and folder under a folder but `.typed-graph`, with the files' bytes.
fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let state = root.join(".typed-graph");
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).expect("a readable folder") {
            let entry = entry.expect("an entry");
            let path = entry.path();
            // The lock file is the one thing an `apply` that writes nothing may leave.
            if path == state {
                continue;
            }
            if path.is_dir() {
                found.push((path.clone(), None));
                pending.push(path);
            } else {
                found.push((path.clone(), Some(fs::read(&path).expect("a readable file"))));
            }
        }
    }
    found.sort();
    found
}

#[gtest]
fn a_created_folder_writes_its_node_file_in_the_canonical_form() -> Result<()> {
    let dir = graph(&[]);
    let create = json!([{"create": {"under": path(""), "name": "Laptop", "type": "thing", "title": "My \"laptop\"",
        "fields": {"price": 1200, "steps": ["z", "y"], "tags": ["b", "a"]}}}]);

    run(&dir, create).or_fail()?;

    expect_eq!(
        read(dir.path(), "Laptop/.node.toml"),
        "type = \"thing\"\ntitle = \"My \\\"laptop\\\"\"\ntags = [\n    \"a\",\n    \"b\",\n]\nsteps = [\n    \"z\",\n    \"y\",\n]\nprice = 1200\n"
    );
    expect_that!(exists(dir.path(), ".typed-graph/journal.json"), eq(false));
    Ok(())
}

#[gtest]
fn a_new_key_comes_at_its_place_among_those_there() -> Result<()> {
    let dir = graph(&[(
        "Thing/.node.toml",
        b"zebra = 1\nprice = 3\ntitle = \"T\"\nid = \"i\"\nrelated = [\"B\", \"A\"]\nparent = []\n",
    )]);

    run(&dir, json!([{"set": path("Thing"), "field": "type", "value": "thing"}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "zebra = 1\nprice = 3\ntitle = \"T\"\nid = \"i\"\ntype = \"thing\"\nrelated = [\"B\", \"A\"]\nparent = []\n"
    );
    Ok(())
}

#[gtest]
fn a_list_the_edits_leave_alone_keeps_its_order() -> Result<()> {
    let dir = graph(&[(
        "Thing/.node.toml",
        b"title = \"T\"\nparent = []\nreplaces = [\"B\", \"A\"]\nrelated = [\"D\"]\n",
    )]);

    run(&dir, json!([{"set": path("Thing"), "field": "type", "value": "thing"}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "type = \"thing\"\ntitle = \"T\"\nparent = []\nreplaces = [\"B\", \"A\"]\nrelated = [\"D\"]\n"
    );
    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    let view = graph.view(graph.resolve(&Ref::parse("Thing")).or_fail()?, true);
    expect_eq!(
        view.replaces,
        Some(vec![json!({"to": {"path": "B"}}), json!({"to": {"path": "A"}})])
    );
    Ok(())
}

fn as_who(who: Writer) -> ApplyOptions {
    ApplyOptions {
        r#as: Some(who),
        ..Default::default()
    }
}

#[gtest]
fn origin_is_the_last_key_on_one_line_and_is_read_back_equal() -> Result<()> {
    let dir = graph(&[("Thing/.node.toml", b"title = \"T\"\nprice = 3\n")]);
    let edits = edits(json!([{"set": path("Thing"), "field": "price", "value": 4},
        {"set": path("Thing"), "field": "signed", "value": "2026-01-01"}]));

    let applied = apply(dir.path(), &edits, &as_who(Writer::Agent)).or_fail()?.applied;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "title = \"T\"\nprice = 4\nsigned = 2026-01-01\norigin = { unconfirmed = [\"price\", \"signed\"] }\n"
    );
    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    let view = graph.view(graph.resolve(&Ref::parse("Thing")).or_fail()?, true);
    expect_eq!(view.revision, applied.changed[0].revision);
    expect_eq!(
        serde_json::to_value(&view.origin).or_fail()?,
        json!({"unconfirmed": ["price", "signed"]})
    );
    Ok(())
}

#[gtest]
fn an_edit_that_changes_only_the_origin_writes_the_metadata() -> Result<()> {
    let dir = graph(&[(
        "Thing/.node.toml",
        b"price = 3\norigin = { by = \"agent\", unconfirmed = [\"price\", \"title\"] }\n",
    )]);

    expect_that!(
        run(&dir, json!([{"confirm": path("Thing"), "field": "title"}])),
        err(anything())
    );
    apply(
        dir.path(),
        &edits(json!([{"confirm": path("Thing"), "field": "title"}])),
        &as_who(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "price = 3\norigin = { by = \"agent\", unconfirmed = [\"price\"] }\n"
    );
    Ok(())
}

#[gtest]
fn an_origin_written_by_hand_is_kept_as_it_is_until_the_next_write_to_it() -> Result<()> {
    let by_hand = "origin = { unconfirmed = [\"b\", \"a\"] }\n";
    let dir = graph(&[("Thing/.node.toml", by_hand.as_bytes())]);

    run(&dir, json!([{"set": path("Thing"), "field": "price", "value": 1}])).or_fail()?;
    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "price = 1\norigin = { unconfirmed = [\"b\", \"a\"] }\n"
    );

    let untouched = graph(&[("Thing/.node.toml", by_hand.as_bytes())]);
    run(&untouched, json!([{"unset": path("Thing"), "field": "price"}])).or_fail()?;
    expect_eq!(read(untouched.path(), "Thing/.node.toml"), by_hand);
    Ok(())
}

#[gtest]
fn a_built_in_part_stored_malformed_refuses_a_write_and_leaves_the_files() -> Result<()> {
    let dir = graph(&[
        ("Thing/.node.toml", b"title = 5\n"),
        ("Other/.node.toml", b"origin = \"Italy\"\n"),
    ]);
    let before = snapshot(dir.path());

    let title = run(&dir, json!([{"set": path("Thing"), "field": "title", "value": "T"}]));
    let origin = apply(
        dir.path(),
        &edits(json!([{"set": path("Other"), "field": "price", "value": 1}])),
        &as_who(Writer::Agent),
    );

    expect_that!(title, err(anything()));
    expect_that!(origin, err(anything()));
    expect_eq!(snapshot(dir.path()), before);
    run(&dir, json!([{"set": path("Other"), "field": "price", "value": 1}])).or_fail()?;
    Ok(())
}

#[gtest]
fn a_note_with_front_matter_keeps_its_text_byte_for_byte() -> Result<()> {
    let text = "# Idea\r\n\r\nSome text  \r\n\tindented\r\n";
    let note = format!("+++\ntype = \"thing\"\ncode = \"c\"\n+++\n{text}");
    let dir = graph(&[("idea.md", note.as_bytes())]);

    run(&dir, json!([{"set": path("idea"), "field": "price", "value": 4}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "idea.md"),
        format!("+++\ntype = \"thing\"\nprice = 4\ncode = \"c\"\n+++\n{text}")
    );
    run(
        &dir,
        json!([{"unset": path("idea"), "field": "price"}, {"unset": path("idea"), "field": "type"}]),
    )
    .or_fail()?;
    run(&dir, json!([{"unset": path("idea"), "field": "code"}])).or_fail()?;
    expect_eq!(read(dir.path(), "idea.md"), text);
    Ok(())
}

#[gtest]
fn a_pdf_gets_a_sidecar_and_loses_it_with_its_last_field() -> Result<()> {
    let dir = graph(&[("contract.pdf", b"%PDF-1")]);

    run(
        &dir,
        json!([{"set": path("contract"), "field": "title", "value": "Contract"}]),
    )
    .or_fail()?;
    expect_eq!(read(dir.path(), "contract.pdf.toml"), "title = \"Contract\"\n");
    expect_eq!(read(dir.path(), "contract.pdf"), "%PDF-1");

    run(&dir, json!([{"unset": path("contract"), "field": "title"}])).or_fail()?;
    expect_that!(exists(dir.path(), "contract.pdf.toml"), eq(false));
    expect_that!(exists(dir.path(), "contract.pdf"), eq(true));
    Ok(())
}

#[gtest]
fn content_with_a_new_extension_renames_the_file_and_its_sidecar() -> Result<()> {
    let dir = graph(&[("scan.pdf", b"old"), ("scan.pdf.toml", b"title = \"Scan\"\n")]);
    let content = json!([{"content": path("scan"), "blob": {"mediaType": "application/x-custom", "extension": "dat", "bytes": "AAEC"}}]);

    run(&dir, content).or_fail()?;

    expect_that!(exists(dir.path(), "scan.pdf"), eq(false));
    expect_that!(exists(dir.path(), "scan.pdf.toml"), eq(false));
    expect_eq!(fs::read(dir.path().join("scan.dat")).or_fail()?, vec![0, 1, 2]);
    expect_eq!(
        read(dir.path(), "scan.dat.toml"),
        "title = \"Scan\"\nmedia_type = \"application/x-custom\"\n"
    );
    Ok(())
}

#[gtest]
fn content_on_a_markdown_note_keeps_its_block() -> Result<()> {
    let dir = graph(&[("n.md", b"+++\ntitle = \"N\"\n+++\nold\n")]);
    let content =
        json!([{"content": path("n"), "blob": {"mediaType": "text/markdown", "extension": "md", "bytes": "IyBIaQo="}}]);

    run(&dir, content).or_fail()?;

    expect_eq!(read(dir.path(), "n.md"), "+++\ntitle = \"N\"\n+++\n# Hi\n");
    Ok(())
}

#[gtest]
fn content_that_a_note_with_a_block_already_has_changes_nothing() -> Result<()> {
    let dir = graph(&[("note.md", b"+++\ntitle = \"T\"\n+++\nsame\n")]);
    let edits = edits(json!([
        {"content": path("note"), "blob": {"mediaType": "text/markdown", "bytes": "c2FtZQo="}},
    ]));
    let as_agent = ApplyOptions {
        r#as: Some(Writer::Agent),
        ..Default::default()
    };

    let written = apply(dir.path(), &edits, &as_agent).or_fail()?;

    expect_eq!(written.applied.changed.len(), 0);
    expect_eq!(read(dir.path(), "note.md"), "+++\ntitle = \"T\"\n+++\nsame\n");
    Ok(())
}

#[gtest]
fn a_created_note_and_a_file_in_a_created_folder_are_written() -> Result<()> {
    let dir = graph(&[]);
    let create = json!([
        {"create": {"under": path(""), "name": "n", "type": "thing", "content": {"mediaType": "text/markdown", "extension": "md", "bytes": "IyBIaQo="}}},
        {"create": {"under": path(""), "name": "Box"}},
        {"create": {"under": path("Box"), "name": "scan", "content": {"mediaType": "application/pdf", "bytes": "JVBERg=="},
                    "fields": {"price": 2}}},
    ]);

    run(&dir, create).or_fail()?;

    expect_eq!(read(dir.path(), "n.md"), "+++\ntype = \"thing\"\n+++\n# Hi\n");
    expect_eq!(read(dir.path(), "Box/scan.pdf"), "%PDF");
    expect_eq!(read(dir.path(), "Box/scan.pdf.toml"), "price = 2\n");
    expect_that!(exists(dir.path(), "Box/.node.toml"), eq(false));
    Ok(())
}

#[gtest]
fn delete_with_subtree_removes_the_folder() -> Result<()> {
    let dir = graph(&[
        ("Drafts/old/a.md", b"a"),
        ("Drafts/old/deep/b.md", b"b"),
        ("Drafts/keep.md", b"k"),
        ("Drafts/x.pdf", b"x"),
        ("Drafts/x.pdf.toml", b"title = \"X\"\n"),
    ]);

    run(
        &dir,
        json!([{"delete": path("Drafts/old"), "subtree": true}, {"delete": path("Drafts/x")}]),
    )
    .or_fail()?;

    expect_that!(exists(dir.path(), "Drafts/old"), eq(false));
    expect_that!(exists(dir.path(), "Drafts/x.pdf"), eq(false));
    expect_that!(exists(dir.path(), "Drafts/x.pdf.toml"), eq(false));
    expect_that!(exists(dir.path(), "Drafts/keep.md"), eq(true));
    Ok(())
}

#[gtest]
fn the_root_keeps_its_format_first() -> Result<()> {
    let dir = graph(&[]);

    run(
        &dir,
        json!([{"set": path(""), "field": "title", "value": "Things"}, {"identify": path("")}]),
    )
    .or_fail()?;

    let written = read(dir.path(), "graph.toml");
    expect_that!(written, starts_with("format = \"0.1\"\nid = \""));
    expect_that!(written, ends_with("title = \"Things\"\n"));
    Ok(())
}

#[gtest]
fn a_dry_run_touches_nothing() -> Result<()> {
    let dir = graph(&[("idea.md", b"x"), ("Drafts/old/a.md", b"a")]);
    let before = snapshot(dir.path());
    let options = ApplyOptions {
        dry_run: true,
        ..Default::default()
    };
    let dry = json!([{"set": path("idea"), "field": "price", "value": 4}, {"delete": path("Drafts"), "subtree": true},
                     {"create": {"under": path(""), "name": "New"}}]);

    let applied = apply(dir.path(), &edits(dry), &options).or_fail()?.applied;

    expect_eq!(snapshot(dir.path()), before);
    expect_eq!(applied.changed.len(), 2);
    Ok(())
}

#[gtest]
fn nothing_changed_writes_nothing() -> Result<()> {
    let dir = graph(&[("idea.md", b"x")]);
    let before = snapshot(dir.path());

    let applied = run(&dir, json!([{"unset": path("idea"), "field": "price"}])).or_fail()?;

    expect_eq!(applied.changed.len(), 0);
    expect_eq!(snapshot(dir.path()), before);
    Ok(())
}

#[gtest]
fn a_refused_apply_writes_nothing() -> Result<()> {
    let dir = graph(&[("idea.md", b"x")]);
    let before = snapshot(dir.path());

    let result = run(&dir, json!([{"set": path("idea"), "field": "price", "value": "free"}]));

    expect_that!(result, err(anything()));
    expect_eq!(snapshot(dir.path()), before);
    Ok(())
}

#[gtest]
fn reading_back_gives_what_the_answer_said() -> Result<()> {
    let dir = graph(&[
        ("Shelf/.node.toml", b"title = \"Shelf\"\n"),
        ("Shelf/note.md", b"+++\nid = \"n\"\n+++\nHi\n"),
    ]);
    let edits = json!([
        {"create": {"under": path("Shelf"), "name": "Phone", "type": "thing", "fields": {"tags": ["x", "y"], "signed": "2026-12-01"}}},
        {"set": path("Shelf/note"), "field": "price", "value": 2.5},
        {"add": path("Shelf/note"), "field": "aliases", "value": "memo"},
        {"content": path("Shelf/note"), "blob": {"mediaType": "text/markdown", "extension": "md", "bytes": "IyBIaQo="}},
    ]);

    let applied = run(&dir, edits).or_fail()?;

    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    for view in &applied.changed {
        let idx = graph.resolve(&Ref::Path(view.path.clone())).or_fail()?;
        expect_eq!(
            serde_json::to_value(graph.view(idx, true)).or_fail()?,
            serde_json::to_value(view).or_fail()?
        );
    }
    expect_eq!(applied.changed.len(), 2);
    Ok(())
}

#[gtest]
fn recovery_finishes_what_is_pending_and_skips_what_is_done() -> Result<()> {
    let dir = graph(&[
        ("a/.x.tmp", b"new x"),
        ("a/y.txt", b"already y"),
        ("a/old.txt", b"o"),
        ("b/c/d.txt", b"d"),
    ]);
    let journal = json!([
        {"mkdir": "z/w"},
        {"rename": ["a/.x.tmp", "z/w/x.txt"]},
        {"rename": ["a/.y.tmp", "a/y.txt"]},
        {"remove": "a/old.txt"},
        {"remove": "a/never.txt"},
        {"removeDir": "b"},
        {"removeDir": "missing"},
    ]);
    put(dir.path(), ".typed-graph/journal.json", journal.to_string().as_bytes());

    recover(dir.path()).or_fail()?;

    expect_eq!(read(dir.path(), "z/w/x.txt"), "new x");
    expect_eq!(read(dir.path(), "a/y.txt"), "already y");
    expect_that!(exists(dir.path(), "a/old.txt"), eq(false));
    expect_that!(exists(dir.path(), "b"), eq(false));
    expect_that!(exists(dir.path(), ".typed-graph/journal.json"), eq(false));
    Ok(())
}

#[gtest]
fn recovery_with_no_journal_creates_nothing() -> Result<()> {
    let dir = graph(&[]);

    recover(dir.path()).or_fail()?;

    expect_that!(exists(dir.path(), ".typed-graph"), eq(false));
    Ok(())
}

#[gtest]
fn a_journal_that_cannot_be_read_is_an_error_and_stays() -> Result<()> {
    let dir = graph(&[]);
    put(dir.path(), ".typed-graph/journal.json", b"[{\"nope\": 1}]");

    let result = recover(dir.path());

    expect_that!(result, err(matches_pattern!(WriteError::Journal { .. })));
    expect_that!(exists(dir.path(), ".typed-graph/journal.json"), eq(true));
    Ok(())
}

#[gtest]
fn an_apply_finishes_a_pending_journal_before_it_reads() -> Result<()> {
    let dir = graph(&[("a/.x.tmp", b"+++\nid = \"pending\"\n+++\ntext\n")]);
    put(
        dir.path(),
        ".typed-graph/journal.json",
        json!([{"rename": ["a/.x.tmp", "a/x.md"]}]).to_string().as_bytes(),
    );

    let applied = run(&dir, json!([{"identify": path("a/x")}])).or_fail()?;

    expect_eq!(applied.changed.len(), 0);
    Ok(())
}

#[gtest]
fn content_keeps_a_file_whose_extension_differs_only_in_case() -> Result<()> {
    let dir = graph(&[("scan.PDF", b"old")]);
    let content = json!([{"content": path("scan"), "blob": {"mediaType": "application/pdf", "extension": "pdf", "bytes": "AAEC"}}]);

    run(&dir, content).or_fail()?;

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .or_fail()?
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("scan"))
        .collect();
    names.sort();
    expect_eq!(names, vec!["scan.PDF".to_owned()]);
    expect_eq!(fs::read(dir.path().join("scan.PDF")).or_fail()?, vec![0, 1, 2]);
    Ok(())
}

#[gtest]
fn an_extension_named_in_another_case_answers_the_revision_read_back() -> Result<()> {
    let dir = graph(&[("scan.PDF", b"old")]);
    let content = json!([{"content": path("scan"), "blob": {"mediaType": "application/pdf", "extension": "pdf", "bytes": "AAEC"}}]);

    let applied = run(&dir, content).or_fail()?;

    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    let idx = graph.resolve(&Ref::parse("scan")).or_fail()?;
    expect_eq!(applied.changed[0].revision, graph.view(idx, false).revision);
    Ok(())
}

#[gtest]
fn content_that_changes_the_type_checks_later_edits_against_the_new_one() -> Result<()> {
    let tree = "\
[rules]
children = { blob = { \"application/pdf\" = \"agreement\", \"image/*\" = \"photo\" } }

[type.agreement.fields]
signed = { kind = \"date\" }

[type.photo.fields]
taken = { kind = \"date\" }
";
    let dir = graph(&[("Docs/.tree.toml", tree.as_bytes()), ("Docs/receipt.jpg", b"jpg")]);
    let to_pdf =
        json!({"content": path("Docs/receipt"), "blob": {"mediaType": "application/pdf", "bytes": "JVBERi0="}});

    let stale_field = run(
        &dir,
        json!([to_pdf, {"set": path("Docs/receipt"), "field": "taken", "value": "2026-01-02"}]),
    );
    let new_field = run(
        &dir,
        json!([to_pdf, {"set": path("Docs/receipt"), "field": "signed", "value": "2026-01-02"}]),
    );

    expect_that!(
        stale_field,
        err(matches_pattern!(ApplyError::Refused(matches_pattern!(ApplyRefusal {
            code: eq(&"unknown_field"),
            ..
        }))))
    );
    let applied = new_field.or_fail()?;
    expect_eq!(applied.changed[0].resolved.name, "agreement");
    Ok(())
}

#[gtest]
fn a_folder_whose_declarations_do_not_parse_can_still_take_metadata() -> Result<()> {
    let dir = graph(&[("Box/.tree.toml", b"[type.x\n")]);

    run(
        &dir,
        json!([{"set": path("Box"), "field": "title", "value": "Box of things"}]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "Box/.node.toml"), "title = \"Box of things\"\n");
    expect_eq!(read(dir.path(), "Box/.tree.toml"), "[type.x\n");
    Ok(())
}

#[gtest]
fn metadata_that_does_not_parse_is_not_written_over() -> Result<()> {
    let sidecar = "id = \"keep\"\nprice = 3\ntitle = \"unterminated\n";
    let note = "+++\nid = \"keep\"\nprice = \n+++\nbody\n";
    let dir = graph(&[
        ("a.pdf", b"%PDF"),
        ("a.pdf.toml", sidecar.as_bytes()),
        ("n.md", note.as_bytes()),
    ]);
    let before = snapshot(dir.path());

    let on_sidecar = run(&dir, json!([{"set": path("a"), "field": "title", "value": "T"}]));
    let on_block = run(
        &dir,
        json!([{"content": path("n"), "blob": {"mediaType": "text/markdown", "extension": "md", "bytes": "IyBIaQo="}}]),
    );

    for result in [on_sidecar, on_block] {
        expect_that!(
            result,
            err(matches_pattern!(ApplyError::Refused(matches_pattern!(ApplyRefusal {
                code: eq(&"files.invalid_metadata"),
                ..
            }))))
        );
    }
    expect_eq!(snapshot(dir.path()), before);
    run(&dir, json!([{"delete": path("a")}, {"delete": path("n")}])).or_fail()?;
    expect_that!(exists(dir.path(), "a.pdf"), eq(false));
    expect_that!(exists(dir.path(), "n.md"), eq(false));
    Ok(())
}

/// The paths of every record the folder reads as, in tree order.
fn record_paths(dir: &TempDir) -> Vec<String> {
    let graph = Graph::load(read_graph(dir.path()).expect("a readable graph"));
    let mut paths = Vec::new();
    let mut pending = vec![graph.tree(0, None, true)];
    while let Some(node) = pending.pop() {
        paths.push(node.record.path.clone());
        pending.extend(node.children.into_iter().rev());
    }
    paths.remove(0);
    paths
}

/// Every record the answer lists reads back from the folder as it said.
fn expect_read_back(dir: &TempDir, applied: &Applied) -> Result<()> {
    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    for view in &applied.changed {
        let idx = graph.resolve(&Ref::Path(view.path.clone())).or_fail()?;
        expect_eq!(
            serde_json::to_value(graph.view(idx, true)).or_fail()?,
            serde_json::to_value(view).or_fail()?
        );
    }
    Ok(())
}

fn names_in(dir: &TempDir, folder: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path().join(folder))
        .expect("a readable folder")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[gtest]
fn a_renamed_note_keeps_its_text_and_moves_its_block_along() -> Result<()> {
    let dir = graph(&[
        ("Shelf/old.md", b"+++\nid = \"n\"\n+++\nText\r\n[a](other.md)\n"),
        ("Shelf/other.md", b"x\n"),
    ]);

    let applied = run(
        &dir,
        json!([{"move": path("Shelf/old"), "to": path("Shelf"), "name": "new"}]),
    )
    .or_fail()?;

    expect_eq!(
        names_in(&dir, "Shelf"),
        vec!["new.md".to_owned(), "other.md".to_owned()]
    );
    expect_eq!(
        read(dir.path(), "Shelf/new.md"),
        "+++\nid = \"n\"\naliases = [\"Shelf/old\"]\n+++\nText\r\n[a](other.md)\n"
    );
    expect_eq!(record_paths(&dir), vec!["Shelf", "Shelf/new", "Shelf/other"]);
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_renamed_file_takes_its_sidecar_and_a_renamed_folder_its_index_file_and_the_rest() -> Result<()> {
    let dir = graph(&[
        ("scan.pdf", b"%PDF"),
        ("scan.pdf.toml", b"title = \"Scan\"\n"),
        ("Task/Task.md", b"the task\n"),
        ("Task/Task.md.toml", b"title = \"T\"\n"),
        ("Task/.obsidian/app.json", b"{}"),
        ("Task/part.md", b"p\n"),
    ]);
    let edits = json!([
        {"move": path("scan"), "to": path(""), "name": "receipt"},
        {"move": path("Task"), "to": path(""), "name": "Job"},
    ]);

    let applied = run(&dir, edits).or_fail()?;

    expect_eq!(
        read(dir.path(), "receipt.pdf.toml"),
        "title = \"Scan\"\naliases = [\"scan\"]\n"
    );
    expect_eq!(fs::read(dir.path().join("receipt.pdf")).or_fail()?, b"%PDF".to_vec());
    expect_eq!(read(dir.path(), "Job/Job.md"), "the task\n");
    expect_eq!(
        read(dir.path(), "Job/Job.md.toml"),
        "title = \"T\"\naliases = [\"Task\"]\n"
    );
    expect_eq!(read(dir.path(), "Job/.obsidian/app.json"), "{}");
    expect_eq!(read(dir.path(), "Job/part.md"), "p\n");
    expect_that!(exists(dir.path(), "Task"), eq(false));
    expect_that!(exists(dir.path(), "scan.pdf"), eq(false));
    expect_eq!(record_paths(&dir), vec!["Job", "Job/part", "receipt"]);
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_moved_folder_carries_what_is_below_it_untouched() -> Result<()> {
    let dir = graph(&[
        ("A/B/c.md", b"c\n"),
        ("A/B/.node.toml", b"title = \"B\"\n"),
        ("A/B/d.pdf", b"d"),
        ("Z/.node.toml", b"title = \"Z\"\n"),
    ]);

    let applied = run(&dir, json!([{"move": path("A/B"), "to": path("Z")}])).or_fail()?;

    expect_eq!(read(dir.path(), "Z/B/c.md"), "c\n");
    expect_eq!(
        read(dir.path(), "Z/B/.node.toml"),
        "title = \"B\"\naliases = [\"A/B\"]\n"
    );
    expect_eq!(read(dir.path(), "Z/B/d.pdf"), "d");
    expect_that!(exists(dir.path(), "A/B"), eq(false));
    expect_eq!(record_paths(&dir), vec!["A", "Z", "Z/B", "Z/B/c", "Z/B/d"]);
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_file_that_gains_a_child_becomes_a_folder_with_its_metadata_where_it_was_kept() -> Result<()> {
    let dir = graph(&[
        ("Task.md", b"+++\nid = \"t\"\n+++\nText\n"),
        ("Scan.pdf", b"%PDF"),
        ("Scan.pdf.toml", b"# kept\ntitle = \"S\"\n"),
        ("LICENSE", b"MIT"),
        ("LICENSE.toml", b"media_type = \"text/plain\"\n"),
    ]);
    let edits = json!([
        {"create": {"under": path("Task"), "name": "Doc"}},
        {"create": {"under": path("Scan"), "name": "Page"}},
        {"create": {"under": path("LICENSE"), "name": "Note"}},
    ]);

    let applied = run(&dir, edits).or_fail()?;

    expect_eq!(read(dir.path(), "Task/Task.md"), "+++\nid = \"t\"\n+++\nText\n");
    expect_eq!(read(dir.path(), "Scan/Scan.pdf"), "%PDF");
    expect_eq!(read(dir.path(), "Scan/.node.toml"), "# kept\ntitle = \"S\"\n");
    expect_eq!(read(dir.path(), "LICENSE/LICENSE"), "MIT");
    expect_eq!(read(dir.path(), "LICENSE/.node.toml"), "media_type = \"text/plain\"\n");
    expect_that!(exists(dir.path(), "Task.md"), eq(false));
    expect_that!(exists(dir.path(), "Scan.pdf.toml"), eq(false));
    expect_that!(exists(dir.path(), "LICENSE.toml"), eq(false));
    expect_eq!(
        record_paths(&dir),
        vec!["LICENSE", "LICENSE/Note", "Scan", "Scan/Page", "Task", "Task/Doc"]
    );
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_folder_whose_last_child_goes_turns_back_into_a_file() -> Result<()> {
    let dir = graph(&[
        ("Task/Task.md", b"+++\nid = \"t\"\n+++\nText\n"),
        ("Task/part.md", b"p\n"),
        ("Scan/Scan.pdf", b"%PDF"),
        ("Scan/.node.toml", b"# kept\ntitle = \"S\"\n"),
        ("Scan/page.md", b"p\n"),
    ]);

    let applied = run(
        &dir,
        json!([{"delete": path("Task/part")}, {"move": path("Scan/page"), "to": path("")}]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "Task.md"), "+++\nid = \"t\"\n+++\nText\n");
    expect_eq!(read(dir.path(), "Scan.pdf.toml"), "# kept\ntitle = \"S\"\n");
    expect_eq!(fs::read(dir.path().join("Scan.pdf")).or_fail()?, b"%PDF".to_vec());
    expect_that!(exists(dir.path(), "Task"), eq(false));
    expect_that!(exists(dir.path(), "Scan"), eq(false));
    expect_eq!(record_paths(&dir), vec!["page", "Scan", "Task"]);
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_folder_stays_a_folder_when_it_holds_more_or_never_had_a_child() -> Result<()> {
    let dir = graph(&[
        ("WithTree/WithTree.md", b"a\n"),
        ("WithTree/.tree.toml", b"[fields]\nx = { kind = \"text\" }\n"),
        ("WithTree/child.md", b"c\n"),
        ("WithOther/WithOther.md", b"a\n"),
        ("WithOther/notes.txt.bak", b"mine"),
        ("WithOther/.hidden", b"mine"),
        ("WithOther/child.md", b"c\n"),
        ("NoBlob/.node.toml", b"title = \"N\"\n"),
        ("NoBlob/child.md", b"c\n"),
        ("Never/Never.md", b"alone\n"),
    ]);
    let edits = json!([
        {"delete": path("WithTree/child")},
        {"delete": path("WithOther/child")},
        {"delete": path("NoBlob/child")},
        {"set": path("Never"), "field": "title", "value": "Still a folder"},
    ]);

    run(&dir, edits).or_fail()?;

    for folder in ["WithTree", "WithOther", "NoBlob", "Never"] {
        expect_that!(dir.path().join(folder).is_dir(), eq(true), "{folder} is a folder");
    }
    expect_that!(exists(dir.path(), "WithOther/.hidden"), eq(true));
    Ok(())
}

#[gtest]
fn a_copy_has_the_bytes_of_the_original_and_its_declarations_but_nothing_outside_the_graph() -> Result<()> {
    let dir = graph(&[
        ("Src/.node.toml", b"id = \"s\"\ntype = \"thing\"\ntitle = \"S\"\n"),
        ("Src/.tree.toml", b"# mine\n[fields]\nx = { kind = \"text\" }\n"),
        ("Src/.obsidian/app.json", b"{}"),
        ("Src/pic.png", b"\x89PNG"),
        ("Src/pic.png.toml", b"id = \"p\"\n"),
        ("Src/note.md", b"+++\nid = \"n\"\n+++\nHello\r\n"),
        ("Dest/.node.toml", b"title = \"D\"\n"),
    ]);

    let applied = run(&dir, json!([{"copy": path("Src"), "to": path("Dest"), "name": "Copy"}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Dest/Copy/.tree.toml"),
        "# mine\n[fields]\nx = { kind = \"text\" }\n"
    );
    expect_eq!(
        read(dir.path(), "Dest/Copy/.node.toml"),
        "type = \"thing\"\ntitle = \"S\"\n"
    );
    expect_eq!(
        fs::read(dir.path().join("Dest/Copy/pic.png")).or_fail()?,
        b"\x89PNG".to_vec()
    );
    // What the sidecar held, an id, isn't copied; so there is nothing to write.
    expect_that!(exists(dir.path(), "Dest/Copy/pic.png.toml"), eq(false));
    expect_eq!(read(dir.path(), "Dest/Copy/note.md"), "Hello\r\n");
    expect_that!(exists(dir.path(), "Dest/Copy/.obsidian"), eq(false));
    // The original is untouched.
    expect_eq!(read(dir.path(), "Src/note.md"), "+++\nid = \"n\"\n+++\nHello\r\n");
    expect_eq!(
        record_paths(&dir),
        vec![
            "Dest",
            "Dest/Copy",
            "Dest/Copy/note",
            "Dest/Copy/pic",
            "Src",
            "Src/note",
            "Src/pic"
        ]
    );
    expect_read_back(&dir, &applied)
}

#[gtest]
fn two_records_swap_names_and_a_record_is_made_where_another_was() -> Result<()> {
    let dir = graph(&[
        ("X/.node.toml", b"title = \"first\"\n"),
        ("X/in.md", b"in x\n"),
        ("Y/.node.toml", b"title = \"second\"\n"),
        ("Y/in.md", b"in y\n"),
        ("gone.md", b"old\n"),
        ("moved.md", b"moving\n"),
    ]);
    let edits = json!([
        {"move": path("X"), "to": path(""), "name": "tmp"},
        {"move": path("Y"), "to": path(""), "name": "X"},
        {"move": path("tmp"), "to": path(""), "name": "Y"},
        {"delete": path("gone")},
        {"create": {"under": path(""), "name": "gone", "content": {"mediaType": "text/markdown", "bytes": "bmV3Cg=="}}},
        {"move": path("moved"), "to": path(""), "name": "elsewhere"},
        {"create": {"under": path(""), "name": "moved", "content": {"mediaType": "text/markdown", "bytes": "dGFrZW4K"}}},
    ]);

    let applied = run(&dir, edits).or_fail()?;

    expect_eq!(read(dir.path(), "X/in.md"), "in y\n");
    expect_eq!(read(dir.path(), "Y/in.md"), "in x\n");
    expect_eq!(
        read(dir.path(), "X/.node.toml"),
        "title = \"second\"\naliases = [\"Y\"]\n"
    );
    expect_eq!(read(dir.path(), "gone.md"), "new\n");
    expect_eq!(
        read(dir.path(), "elsewhere.md"),
        "+++\naliases = [\"moved\"]\n+++\nmoving\n"
    );
    expect_eq!(read(dir.path(), "moved.md"), "taken\n");
    expect_eq!(
        names_in(&dir, "."),
        vec![
            ".tree.toml",
            ".typed-graph",
            "X",
            "Y",
            "elsewhere.md",
            "gone.md",
            "graph.toml",
            "moved.md"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>()
    );
    expect_read_back(&dir, &applied)
}

#[gtest]
fn a_file_is_renamed_only_in_case() -> Result<()> {
    let dir = graph(&[("notes.md", b"n\n"), ("Folder/x.md", b"x\n")]);

    let applied = run(
        &dir,
        json!([{"move": path("notes"), "to": path(""), "name": "Notes"}, {"move": path("Folder"), "to": path(""), "name": "FOLDER"}]),
    )
    .or_fail()?;

    let names = names_in(&dir, ".");
    expect_that!(names, contains(eq("Notes.md")));
    expect_that!(names, contains(eq("FOLDER")));
    expect_eq!(read(dir.path(), "FOLDER/x.md"), "x\n");
    expect_eq!(record_paths(&dir), vec!["FOLDER", "FOLDER/x", "Notes"]);
    expect_read_back(&dir, &applied)
}

#[cfg(unix)]
#[gtest]
fn something_outside_the_graph_where_a_record_goes_is_refused_and_nothing_is_written() -> Result<()> {
    let dir = graph(&[("a.md", b"a\n"), ("B/b.md", b"b\n")]);
    std::os::unix::fs::symlink("b.md", dir.path().join("B/Taken.md")).or_fail()?;
    let before = snapshot(dir.path());

    let result = run(&dir, json!([{"move": path("a"), "to": path("B"), "name": "Taken"}]));

    let Err(ApplyError::Refused(refusal)) = result else {
        fail!("expected a refusal, got {result:?}")?;
        return Ok(());
    };
    expect_eq!(refusal.code, "files.path_taken");
    expect_that!(refusal.message, contains_substring("B/Taken.md"));
    expect_eq!(snapshot(dir.path()), before);
    expect_that!(exists(dir.path(), ".typed-graph/journal.json"), eq(false));
    Ok(())
}

#[gtest]
fn a_sidecar_that_is_not_read_moves_with_its_file_and_is_deleted_with_it() -> Result<()> {
    let dir = graph(&[
        ("a.md", b"+++\nid = \"read\"\n+++\ntext\n"),
        ("a.md.toml", b"id = \"unread\"\n"),
        ("b.md", b"+++\nid = \"b\"\n+++\ntext\n"),
        ("b.md.toml", b"id = \"unread\"\n"),
    ]);

    run(
        &dir,
        json!([{"move": path("a"), "to": path(""), "name": "c"}, {"delete": path("b")}]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "c.md.toml"), "id = \"unread\"\n");
    expect_that!(exists(dir.path(), "a.md.toml"), eq(false));
    expect_that!(exists(dir.path(), "b.md.toml"), eq(false));
    expect_eq!(record_paths(&dir), vec!["c"]);
    Ok(())
}

#[gtest]
fn a_move_that_is_a_dry_run_writes_nothing_and_answers_the_same() -> Result<()> {
    let dir = graph(&[("A/x.md", b"[l](../B/y.md)\n"), ("B/y.md", b"y\n")]);
    let before = snapshot(dir.path());
    let edits = edits(json!([{"move": path("B"), "to": path("A")}]));

    let dry = apply(
        dir.path(),
        &edits,
        &ApplyOptions {
            dry_run: true,
            ..Default::default()
        },
    )
    .or_fail()?
    .applied;
    let real = apply(dir.path(), &edits, &ApplyOptions::default()).or_fail()?.applied;

    expect_eq!(snapshot(dir.path()) == before, false);
    expect_eq!(
        serde_json::to_value(&dry).or_fail()?["rewritten"],
        serde_json::to_value(&real).or_fail()?["rewritten"]
    );
    expect_eq!(read(dir.path(), "A/x.md"), "[l](B/y.md)\n");
    Ok(())
}

#[gtest]
fn a_move_rewrites_the_links_in_other_files_and_the_graph_reads_back_whole() -> Result<()> {
    let dir = graph(&[
        ("Notes/a.md", b"+++\nid = \"a\"\n+++\nSee [b](b.md) and ![p](pic.png)\n"),
        ("Notes/b.md", b"b\n"),
        ("Notes/pic.png", b"\x89PNG"),
        ("Elsewhere/c.md", b"[a](../Notes/a.md#top) and [b](/Notes/b.md)\n"),
        ("Archive/.node.toml", b"title = \"A\"\n"),
    ]);

    let applied = run(&dir, json!([{"move": path("Notes"), "to": path("Archive")}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Archive/Notes/a.md"),
        "+++\nid = \"a\"\n+++\nSee [b](b.md) and ![p](pic.png)\n"
    );
    expect_eq!(
        read(dir.path(), "Elsewhere/c.md"),
        "[a](../Archive/Notes/a.md#top) and [b](/Archive/Notes/b.md)\n"
    );
    expect_eq!(applied.rewritten.len(), 2);
    let graph = Graph::load(read_graph(dir.path()).or_fail()?);
    let report = graph.check(0, true);
    expect_eq!(report.problems.len(), 0);
    expect_read_back(&dir, &applied)
}

#[gtest]
fn metadata_that_does_not_parse_blocks_a_move_of_its_record_but_not_of_what_is_above_it() -> Result<()> {
    let dir = graph(&[
        ("Y/bad.md", b"+++\nnot = [valid\n+++\ntext\n"),
        ("Y/.node.toml", b"title = \"Y\"\n"),
    ]);

    let moved_below = run(&dir, json!([{"move": path("Y"), "to": path(""), "name": "Z"}]));
    let moved_itself = run(&dir, json!([{"move": path("Z/bad"), "to": path("")}]));

    expect_that!(moved_below, ok(anything()));
    expect_eq!(read(dir.path(), "Z/bad.md"), "+++\nnot = [valid\n+++\ntext\n");
    let Err(ApplyError::Refused(refusal)) = moved_itself else {
        fail!("expected a refusal")?;
        return Ok(());
    };
    expect_eq!(refusal.code, "files.invalid_metadata");
    expect_eq!(read(dir.path(), "Z/bad.md"), "+++\nnot = [valid\n+++\ntext\n");
    Ok(())
}

#[gtest]
fn a_path_two_records_would_be_written_at_is_refused_and_nothing_is_written() -> Result<()> {
    let dir = graph(&[
        ("A/LICENSE", b"mit"),
        ("B/README.md", b"readme\n"),
        ("C/.node.toml", b"title = \"C\"\n"),
    ]);
    let before = snapshot(dir.path());

    let result = run(
        &dir,
        json!([{"move": path("A/LICENSE"), "to": path("C"), "name": "README.md"}, {"move": path("B/README"), "to": path("C")}]),
    );

    let Err(ApplyError::Refused(refusal)) = result else {
        fail!("expected a refusal, got {result:?}")?;
        return Ok(());
    };
    expect_eq!(refusal.code, "files.path_taken");
    expect_that!(refusal.message, contains_substring("two records"));
    expect_eq!(snapshot(dir.path()), before);
    Ok(())
}

#[cfg(unix)]
#[gtest]
fn something_a_moved_folder_holds_where_a_record_is_made_in_it_is_refused() -> Result<()> {
    let dir = graph(&[("X/in.md", b"in\n")]);
    std::os::unix::fs::symlink("in.md", dir.path().join("X/new.md")).or_fail()?;
    let before = snapshot(dir.path());

    let result = run(
        &dir,
        json!([
            {"move": path("X"), "to": path(""), "name": "Y"},
            {"create": {"under": path("Y"), "name": "new", "content": {"mediaType": "text/markdown", "bytes": "eAo="}}},
        ]),
    );

    let Err(ApplyError::Refused(refusal)) = result else {
        fail!("expected a refusal, got {result:?}")?;
        return Ok(());
    };
    expect_eq!(refusal.code, "files.path_taken");
    expect_eq!(snapshot(dir.path()), before);
    Ok(())
}

#[gtest]
fn a_copy_of_what_does_not_read_is_refused_even_when_the_original_goes() -> Result<()> {
    let dir = graph(&[
        ("D/.node.toml", b"title = \"unterminated\n"),
        ("F/.node.toml", b"title = \"F\"\n"),
        ("F/.tree.toml", b"[fields\n"),
        ("E/.node.toml", b"title = \"E\"\n"),
    ]);
    let before = snapshot(dir.path());

    let node = run(
        &dir,
        json!([{"copy": path("D"), "to": path("E")}, {"delete": path("D"), "subtree": true}]),
    );
    let tree = run(&dir, json!([{"copy": path("F"), "to": path("E")}]));

    for result in [node, tree] {
        expect_that!(
            result,
            err(matches_pattern!(ApplyError::Refused(matches_pattern!(ApplyRefusal {
                code: eq(&"files.invalid_metadata"),
                ..
            }))))
        );
    }
    expect_eq!(snapshot(dir.path()), before);
    Ok(())
}

#[gtest]
fn a_note_whose_metadata_the_edits_leave_keeps_it_byte_for_byte_when_only_its_links_change() -> Result<()> {
    let block = "+++\n# my comment\nid = \"n\"\n\ntitle   =  \"N\"\n+++\n[l](../B/x.md)\n";
    let dir = graph(&[
        ("A/n.md", block.as_bytes()),
        ("A/m.md", b"[l](../B/x.md)\n"),
        ("A/m.md.toml", b"# kept\ntitle   = \"M\"\n"),
        ("A/p.md", b"[l](../B/x.md)\n"),
        ("A/p.md.toml", b"title = \"unterminated\n"),
        ("B/x.md", b"x\n"),
    ]);

    run(&dir, json!([{"move": path("B"), "to": path(""), "name": "D"}])).or_fail()?;

    expect_eq!(read(dir.path(), "A/n.md"), block.replace("../B/x.md", "../D/x.md"));
    expect_eq!(read(dir.path(), "A/m.md"), "[l](../D/x.md)\n");
    expect_eq!(read(dir.path(), "A/m.md.toml"), "# kept\ntitle   = \"M\"\n");
    expect_eq!(read(dir.path(), "A/p.md"), "[l](../D/x.md)\n");
    expect_eq!(read(dir.path(), "A/p.md.toml"), "title = \"unterminated\n");
    Ok(())
}

#[gtest]
fn a_note_with_a_broken_block_is_still_refused_when_only_its_links_change() -> Result<()> {
    let dir = graph(&[("A/n.md", b"+++\nid = \n+++\n[l](../B/x.md)\n"), ("B/x.md", b"x\n")]);

    let result = run(&dir, json!([{"move": path("B"), "to": path("A")}]));

    expect_that!(
        result,
        err(matches_pattern!(ApplyError::Refused(matches_pattern!(ApplyRefusal {
            code: eq(&"files.invalid_metadata"),
            ..
        }))))
    );
    Ok(())
}

#[gtest]
fn files_that_differ_in_their_extension_are_written_each_by_its_path() -> Result<()> {
    let dir = graph(&[("Parts/clip.3mf", b"model"), ("Parts/clip.stl", b"export")]);
    let edits = json!([{"set": {"path": "Parts/clip.stl"}, "field": "title", "value": "The export"}]);

    let applied = run(&dir, edits).or_fail()?;

    expect_eq!(applied.changed[0].path, "Parts/clip.stl");
    expect_eq!(applied.changed[0].problems.len(), 0);
    expect_that!(exists(dir.path(), "Parts/clip.stl.toml"), eq(true));
    expect_that!(exists(dir.path(), "Parts/clip.3mf.toml"), eq(false));
    Ok(())
}

const COMMENTED: &str = "\
# Bags I sell
# and some I keep

# the name on the shop
title   = 'Bags'   # short

# Numbers
price = 12 # with tax
tags = [ # materials
    # from the tannery
    \"leather\", # 3 mm
    \"felt\", # grey
]
# the end
";

#[gtest]
fn a_change_keeps_the_comments_and_layout_of_the_rest() -> Result<()> {
    let dir = graph(&[("Thing/.node.toml", COMMENTED.as_bytes())]);

    run(
        &dir,
        json!([
            {"set": path("Thing"), "field": "type", "value": "thing"},
            {"set": path("Thing"), "field": "price", "value": 15},
            {"set": path("Thing"), "field": "tags", "value": ["leather", "cork"]},
        ]),
    )
    .or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        COMMENTED
            .replace("# the name", "type = \"thing\"\n# the name")
            .replace("12", "15")
            .replace("    \"felt\", # grey\n", "")
            .replace("    # from", "    \"cork\",\n    # from")
    );
    Ok(())
}

#[gtest]
fn a_comment_above_what_goes_stays_and_the_one_on_its_line_goes() -> Result<()> {
    let dir = graph(&[("Thing/.node.toml", COMMENTED.as_bytes())]);

    run(
        &dir,
        json!([
            {"unset": path("Thing"), "field": "price"},
            {"set": path("Thing"), "field": "tags", "value": []},
        ]),
    )
    .or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "# Bags I sell\n# and some I keep\n\n# the name on the shop\ntitle   = 'Bags'   # short\n\n# Numbers\n\
         tags = [ # materials\n    # from the tannery\n]\n# the end\n"
    );
    Ok(())
}

#[gtest]
fn what_is_added_and_taken_out_again_leaves_the_file_as_it_was() -> Result<()> {
    let windows = COMMENTED.replace('\n', "\r\n");
    let note = format!("+++\r\n{windows}+++\r\ntext\r\n");
    for (file, text) in [
        ("Thing/.node.toml", COMMENTED),
        ("Thing/.node.toml", "# only a comment\n"),
        ("Thing/.node.toml", "[size]\n# in cm\nwidth = 3\n"),
        ("Thing.md", note.as_str()),
    ] {
        let dir = graph(&[(file, text.as_bytes())]);

        run(
            &dir,
            json!([
                {"set": path("Thing"), "field": "type", "value": "thing"},
                {"set": path("Thing"), "field": "code", "value": "x"},
            ]),
        )
        .or_fail()?;
        let between = read(dir.path(), file);
        run(
            &dir,
            json!([{"unset": path("Thing"), "field": "type"}, {"unset": path("Thing"), "field": "code"}]),
        )
        .or_fail()?;

        expect_that!(between, contains_substring("code = \"x\""));
        expect_eq!(read(dir.path(), file), text);
    }
    Ok(())
}

#[gtest]
fn comments_stay_with_links_that_a_move_rewrites() -> Result<()> {
    let dir = graph(&[
        ("Old/Sofa/contract.txt", b"a"),
        ("Old/Bed/contract.txt", b"b"),
        (
            "Thing/.node.toml",
            b"related = [\n    \"Old/Sofa/contract\", # sofa\n    # cheap\n    { to = 'Old/Bed/contract', note = \"n\" }, # bed\n]\n",
        ),
    ]);

    run(&dir, json!([{"move": path("Old"), "to": path(""), "name": "New"}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "related = [\n    \"New/Sofa/contract\", # sofa\n    # cheap\n    { to = \"New/Bed/contract\", note = \"n\" }, # bed\n]\n"
    );
    Ok(())
}

#[gtest]
fn lists_and_groups_written_as_tables_stay_tables() -> Result<()> {
    let text = "# sizes\n[size]\nwidth = 3 # cm\nheight = 4\n\n# bought\n[[parts]]\nname = \"zip\" # black\n";
    let dir = graph(&[("Thing/.node.toml", text.as_bytes())]);

    run(&dir, json!([{"set": path("Thing"), "field": "title", "value": "T"}])).or_fail()?;

    expect_eq!(read(dir.path(), "Thing/.node.toml"), format!("title = \"T\"\n{text}"));
    Ok(())
}

/// Sets the field `parts` of a record whose file holds `text`, and returns the file.
fn with_parts(text: &str, parts: Value) -> String {
    let dir = graph(&[("Thing/.node.toml", text.as_bytes())]);
    let tree = format!(
        "{DECLARATIONS}\n[fields.parts]\nkind = \"group\"\nmany = true\nordered = true\n[fields.parts.fields]\n\
         x = {{ kind = \"number\" }}\ny = {{ kind = \"text\" }}\n"
    );
    put(dir.path(), ".tree.toml", tree.as_bytes());
    run(&dir, json!([{"set": path("Thing"), "field": "parts", "value": parts}])).expect("it applies");
    read(dir.path(), "Thing/.node.toml")
}

const PARTS: &str = "\
# K
title = 'k' # kk

# first
[[parts]]
x = 1 # one
y = '''
long
text''' # a

# second
[[parts]]
x = 2 # two
y = 'b' # b

# after
[other]
z = 1
";

#[gtest]
fn tables_of_a_list_change_places_with_their_comments() {
    let changed = with_parts(PARTS, json!([{"x": 2, "y": "b"}, {"x": 1, "y": "long\ntext"}]));

    let at = |text: &str| PARTS.find(text).unwrap_or_default();
    let (first, second, after) = (at("# first"), at("# second"), at("# after"));
    expect_eq!(
        changed,
        [
            &PARTS[..first],
            &PARTS[second..after],
            &PARTS[first..second],
            &PARTS[after..]
        ]
        .concat()
    );
}

#[gtest]
fn only_the_entry_that_changed_is_written_in_the_tables_of_a_list() {
    let both = with_parts(PARTS, json!([{"x": 10, "y": "long\ntext"}, {"x": 20, "y": "b"}]));
    expect_eq!(both, PARTS.replace("x = 1", "x = 10").replace("x = 2", "x = 20"));

    let twice = "[[parts]]\nx = 1 # one\n\n[[parts]]\nx = 1 # two\n";
    let one = with_parts(twice, json!([{"x": 2}, {"x": 1}]));
    expect_eq!(one, "[[parts]]\nx = 2 # one\n\n[[parts]]\nx = 1 # two\n");
}

#[gtest]
fn a_hash_in_a_text_is_no_comment() -> Result<()> {
    let dir = graph(&[("Thing/.node.toml", b"tags = ['#x', '#y']\n")]);

    run(&dir, json!([{"set": path("Thing"), "field": "tags", "value": ["#x"]}])).or_fail()?;

    expect_eq!(read(dir.path(), "Thing/.node.toml"), "tags = [\"#x\"]\n");
    Ok(())
}

#[gtest]
fn a_commented_link_given_a_note_is_the_same_link_and_another_link_is_not() -> Result<()> {
    let dir = graph(&[
        ("Shop/a.txt", b"a"),
        ("Shop/b.txt", b"b"),
        ("Shop/c.txt", b"c"),
        (
            "Thing/.node.toml",
            b"related = [\n    { to = 'Shop/a', note = 'm' }, # fav\n    'Shop/b', # bb\n]\n",
        ),
    ]);
    let related = json!([{"to": path("Shop/c"), "note": "m"}, {"to": path("Shop/b"), "note": "n"}]);

    run(
        &dir,
        json!([{"set": path("Thing"), "field": "related", "value": related}]),
    )
    .or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        "related = [\n    { to = \"Shop/b\", note = \"n\" }, # bb\n    { to = \"Shop/c\", note = \"m\" },\n]\n"
    );
    Ok(())
}

#[gtest]
fn a_text_that_is_the_same_as_a_link_is_left_alone_when_the_link_follows_a_move() -> Result<()> {
    let text = "title = 'Shop' # tt\ntags = [\n    'Shop', # where\n    'q',\n]\nrelated = ['Shop'] # it\n";
    let dir = graph(&[("Shop/a.txt", b"a"), ("Thing/.node.toml", text.as_bytes())]);

    run(&dir, json!([{"move": path("Shop"), "to": path(""), "name": "Store"}])).or_fail()?;

    expect_eq!(
        read(dir.path(), "Thing/.node.toml"),
        text.replace("['Shop']", "[\"Store\"]")
    );
    Ok(())
}

#[gtest]
fn a_record_is_not_put_where_the_settings_ignore_it() {
    let dir = graph(&[
        (
            ".service/settings/.node.toml",
            b"ignore = [\"*/Build\", \"**/*.tmp\"]\n",
        ),
        ("Code/a.txt", b"a"),
        ("Build/b.txt", b"b"),
    ]);
    let before = snapshot(dir.path());
    let cases = [
        json!([{"create": {"under": path("Code"), "name": "build"}}]),
        json!([{"move": path("Build"), "to": path("Code")}]),
        json!([{"create": {"under": path("Code"), "name": "c", "content": {"mediaType": "text/plain", "extension": "tmp", "bytes": "Yw=="}}}]),
    ];

    for case in cases {
        let refused = run(&dir, case.clone());

        expect_that!(
            refused,
            err(matches_pattern!(ApplyError::Refused(matches_pattern!(ApplyRefusal {
                code: eq(&"files.path_ignored"),
                ..
            })))),
            "{case}"
        );
    }
    expect_eq!(snapshot(dir.path()), before);
}

#[gtest]
fn records_that_are_there_may_be_ignored_by_an_edit() -> Result<()> {
    let dir = graph(&[
        (".service/settings/.node.toml", b"links = [\"markdown\"]\n"),
        ("Code/a.txt", b"a"),
    ]);

    run(
        &dir,
        json!([{"set": path(".service/settings"), "field": "ignore", "value": ["Code"]}]),
    )?;

    expect_eq!(read(dir.path(), "Code/a.txt"), "a");
    let names: Vec<String> = read_graph(dir.path())?.into_iter().skip(1).map(|r| r.name).collect();
    expect_eq!(names, vec![".service", "settings"]);
    Ok(())
}

#[gtest]
fn links_are_rewritten_by_whether_the_note_keeps_its_folder() -> Result<()> {
    let text = b"[c](../c.md)\n";
    let dir = graph(&[
        ("A/c.md", b"c"),
        ("A/Turns/Turns.md", text),
        ("A/Turns/part.md", b"p"),
        ("A/Stays/Stays.md", text),
        ("A/Stays/part.md", b"p"),
        ("A/Stays/.workspaces/x", b"mine"),
        ("A/Alone/Alone.md", text),
        ("A/note.md", b"[c](c.md)\n"),
        ("B/b.md", b"b"),
    ]);

    run(
        &dir,
        json!([
            {"delete": path("A/Turns/part")},
            {"delete": path("A/Stays/part")},
            {"move": path("A/Alone"), "to": path("B")},
            {"set": path("A/note"), "field": "declares.fields.x", "value": {"kind": "text"}},
        ]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "A/Turns.md"), "[c](c.md)\n");
    expect_eq!(read(dir.path(), "A/Stays/Stays.md"), "[c](../c.md)\n");
    expect_eq!(read(dir.path(), "B/Alone/Alone.md"), "[c](../../A/c.md)\n");
    expect_eq!(read(dir.path(), "A/note/note.md"), "[c](../c.md)\n");
    Ok(())
}

#[gtest]
fn a_copy_of_a_note_in_its_own_folder_has_one_too_and_links_to_itself() -> Result<()> {
    let dir = graph(&[("A/c.md", b"c"), ("A/Alone/Alone.md", b"[me](Alone.md) [c](../c.md)\n")]);

    run(
        &dir,
        json!([{"copy": path("A/Alone"), "to": path("A"), "name": "Copy"}]),
    )
    .or_fail()?;

    // A link to what isn't copied stays as written.
    expect_eq!(read(dir.path(), "A/Copy/Copy.md"), "[me](Copy.md) [c](../c.md)\n");
    Ok(())
}

#[gtest]
fn links_to_the_index_file_of_their_own_folder_stay_in_it_when_it_is_renamed() -> Result<()> {
    let dir = graph(&[
        ("A/Alone/Alone.md", b"[me](Alone.md#part)\n"),
        ("A/Task/Task.md", b"[me](Task.md)\n"),
        ("A/Task/part.md", b"[up](Task.md)\n"),
    ]);

    run(
        &dir,
        json!([
            {"move": path("A/Alone"), "to": path("A"), "name": "New"},
            {"move": path("A/Task"), "to": path("A"), "name": "Job"},
        ]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "A/New/New.md"), "[me](New.md#part)\n");
    expect_eq!(read(dir.path(), "A/Job/Job.md"), "[me](Job.md)\n");
    expect_eq!(read(dir.path(), "A/Job/part.md"), "[up](Job.md)\n");
    Ok(())
}

#[gtest]
fn links_to_the_index_file_of_a_folder_that_turns_into_a_file_name_the_file() -> Result<()> {
    let dir = graph(&[
        ("A/Task/Task.md", b"[me](Task.md)\n"),
        ("A/Task/part.md", b"p\n"),
        ("A/note.md", b"[t](Task/Task.md)\n"),
    ]);

    run(
        &dir,
        json!([
            {"delete": path("A/Task/part")},
            {"move": path("A/Task"), "to": path("A"), "name": "Job"},
        ]),
    )
    .or_fail()?;

    expect_that!(read(dir.path(), "A/Job.md"), ends_with("[me](Job.md)\n"));
    expect_eq!(read(dir.path(), "A/note.md"), "[t](Job.md)\n");
    Ok(())
}

#[gtest]
fn declarations_set_and_unset_in_one_apply_leave_the_links_as_they_were() -> Result<()> {
    let dir = graph(&[("A/c.md", b"c"), ("A/note.md", b"[c](c.md)\n")]);

    run(
        &dir,
        json!([
            {"set": path("A/note"), "field": "declares.fields.x", "value": {"kind": "text"}},
            {"unset": path("A/note"), "field": "declares.fields.x"},
        ]),
    )
    .or_fail()?;

    expect_eq!(read(dir.path(), "A/note.md"), "[c](c.md)\n");
    Ok(())
}
