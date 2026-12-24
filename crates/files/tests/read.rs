use googletest::prelude::*;
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use typed_graph_core::{FieldValue, Graph, RecordInput, Ref, Writer};
use typed_graph_files::{ReadError, find_root, read_graph};

const GRAPH: &str = "format = \"0.1\"\n";

/// A graph folder holding the given files, each written with its parent folders.
fn graph(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    write(dir.path(), "graph.toml", GRAPH);
    for (path, content) in files {
        write(dir.path(), path, content);
    }
    dir
}

fn write(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

fn names(records: &[RecordInput]) -> Vec<&str> {
    records.iter().skip(1).map(|r| r.name.as_str()).collect()
}

fn named<'a>(records: &'a [RecordInput], name: &str) -> &'a RecordInput {
    records.iter().find(|r| r.name == name).expect("a record with the name")
}

fn problem_codes(record: &RecordInput) -> Vec<&str> {
    record.problems.iter().map(|p| p.code.as_str()).collect()
}

#[gtest]
fn the_root_is_found_by_walking_up() {
    let dir = graph(&[("a/b/c.txt", "x")]);
    let nested = dir.path().join("a/b");

    let found = find_root(&nested);

    expect_eq!(found.ok(), fs::canonicalize(dir.path()).ok());
}

#[gtest]
fn no_graph_outside_one() {
    let dir = TempDir::new().expect("a temp dir");

    expect_that!(find_root(dir.path()), err(matches_pattern!(ReadError::NoGraph { .. })));
    expect_that!(read_graph(dir.path()), err(matches_pattern!(ReadError::NoGraph { .. })));
}

#[gtest]
fn the_format_must_be_there_and_0() {
    let missing = TempDir::new().expect("a temp dir");
    write(missing.path(), "graph.toml", "title = \"x\"\n");
    let newer = TempDir::new().expect("a temp dir");
    write(newer.path(), "graph.toml", "format = \"1.0\"\n");
    let broken = TempDir::new().expect("a temp dir");
    write(broken.path(), "graph.toml", "format = ");

    expect_that!(
        read_graph(missing.path()),
        err(matches_pattern!(ReadError::FormatMissing))
    );
    expect_that!(
        read_graph(newer.path()),
        err(matches_pattern!(ReadError::FormatUnsupported { found: eq("1.0") }))
    );
    expect_that!(
        read_graph(broken.path()),
        err(matches_pattern!(ReadError::GraphToml { .. }))
    );
}

#[gtest]
fn the_root_takes_graph_toml_without_the_format() -> Result<()> {
    let dir = TempDir::new().or_fail()?;
    write(
        dir.path(),
        "graph.toml",
        "format = \"0.1\"\ntitle = \"Things\"\nowner = \"me\"\n",
    );

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(records.len(), 1);
    expect_eq!(records[0].title.as_deref(), Some("Things"));
    expect_eq!(records[0].fields.keys().collect::<Vec<_>>(), vec!["owner"]);
    Ok(())
}

#[gtest]
fn dot_names_are_ignored_and_the_service_tree_is_read() -> Result<()> {
    let dir = graph(&[
        (".obsidian/x", "x"),
        (".git/y", "y"),
        (".service/settings/.node.toml", "k = 1\n"),
        ("A.txt", "a"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(names(&records), vec![".service", "settings", "A"]);
    Ok(())
}

#[gtest]
fn an_index_file_is_the_folders_blob_and_the_second_candidate_a_child() -> Result<()> {
    let dir = graph(&[
        ("Scan/Scan.pdf", "pdf"),
        ("Scan/Scan.md", "# scan"),
        ("Plain/other.txt", "x"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    let scan = named(&records, "Scan");
    expect_eq!(scan.blob.as_ref().map(|b| b.extension.as_str()), Some("md"));
    expect_eq!(records.iter().filter(|r| r.name == "Scan").count(), 2);
    expect_eq!(named(&records, "Plain").blob.is_none(), true);
    Ok(())
}

#[gtest]
fn a_blob_has_media_type_size_and_hash() -> Result<()> {
    let dir = graph(&[("contract.pdf", "abc")]);

    let records = read_graph(dir.path()).or_fail()?;

    let blob = records[1].blob.clone().or_fail()?;
    expect_eq!(blob.media_type, "application/pdf");
    expect_eq!(blob.extension, "pdf");
    expect_eq!(blob.size, 3);
    expect_eq!(
        blob.hash,
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    Ok(())
}

#[gtest]
fn media_type_comes_from_the_metadata_when_the_extension_says_nothing() -> Result<()> {
    let dir = graph(&[
        ("LICENSE", "text"),
        ("LICENSE.toml", "media_type = \"text/plain\"\nid = \"l\"\n"),
        ("blob", "x"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    let license = named(&records, "LICENSE");
    expect_eq!(license.blob.as_ref().map(|b| b.media_type.as_str()), Some("text/plain"));
    expect_eq!(license.id.as_deref(), Some("l"));
    expect_eq!(license.fields.len(), 0);
    expect_eq!(names(&records), vec!["LICENSE", "blob"]);
    expect_eq!(
        named(&records, "blob").blob.as_ref().map(|b| b.media_type.as_str()),
        Some("application/octet-stream")
    );
    Ok(())
}

#[gtest]
fn sidecar_metadata_and_a_lone_toml_file() -> Result<()> {
    let dir = graph(&[
        ("contract.pdf", "x"),
        ("contract.pdf.toml", "id = \"c\"\nsigned = 2026-01-02\n"),
        ("notes.toml", "a = 1\n"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(names(&records), vec!["contract", "notes"]);
    expect_eq!(named(&records, "contract").id.as_deref(), Some("c"));
    expect_eq!(
        named(&records, "contract").fields.get("signed"),
        Some(&FieldValue::Date("2026-01-02".into()))
    );
    expect_eq!(
        named(&records, "notes").blob.as_ref().map(|b| b.extension.as_str()),
        Some("toml")
    );
    Ok(())
}

#[gtest]
fn front_matter_is_read_and_twice_is_a_warning() -> Result<()> {
    let dir = graph(&[
        ("a.md", "+++\nid = \"a\"\ntitle = \"A\"\n+++\ntext\n"),
        ("b.md", "+++\nid = \"b\"\n+++\n"),
        ("b.md.toml", "id = \"other\"\n"),
        ("Folder/Folder.md", "+++\nid = \"f\"\n+++\n"),
        ("Folder/.node.toml", "id = \"node\"\n"),
        ("c.md", "no front matter\n+++\nid = \"x\"\n+++\n"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(named(&records, "a").id.as_deref(), Some("a"));
    expect_eq!(named(&records, "a").title.as_deref(), Some("A"));
    expect_eq!(named(&records, "b").id.as_deref(), Some("b"));
    expect_eq!(problem_codes(named(&records, "b")), vec!["files.metadata_twice"]);
    expect_eq!(named(&records, "Folder").id.as_deref(), Some("f"));
    expect_eq!(problem_codes(named(&records, "Folder")), vec!["files.metadata_twice"]);
    expect_eq!(named(&records, "c").id, None);
    Ok(())
}

#[gtest]
fn bad_toml_is_a_warning_in_each_place() -> Result<()> {
    let dir = graph(&[
        ("f.txt", "x"),
        ("f.txt.toml", "a = "),
        ("m.md", "+++\na = \n+++\n"),
        ("Dir/.node.toml", "a = "),
        ("Dir/.tree.toml", "a = "),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(problem_codes(named(&records, "f")), vec!["files.invalid_metadata"]);
    expect_eq!(problem_codes(named(&records, "m")), vec!["files.invalid_metadata"]);
    expect_eq!(
        problem_codes(named(&records, "Dir")),
        vec!["files.invalid_metadata", "files.invalid_metadata"]
    );
    expect_that!(
        named(&records, "Dir").problems[1].message,
        starts_with("Dir/.tree.toml ")
    );
    expect_eq!(named(&records, "Dir").declares.is_none(), true);
    Ok(())
}

#[gtest]
fn tree_toml_is_read_as_declarations() -> Result<()> {
    let dir = graph(&[
        (
            "T/.tree.toml",
            "[[rules.match]]\npattern = \"B/*\"\ntype = \"second\"\n\n[[rules.match]]\npattern = \"A/**\"\ntype = \"first\"\n\n\
             [rules]\nchildren = { container = \"first\", blob = { \"text/*\" = \"second\" } }\n\n\
             [type.first]\nunder = [\"second\"]\nchildren = \"second\"\n\n\
             [type.first.fields]\nwhen = { kind = \"date\", default = 2026-01-02 }\ntags = { kind = \"text\", many = true }\n\n\
             [source_kinds.web]\ndescription = \"A page\"\n",
        ),
        (".tree.toml", "[fields.size]\nkind = \"number\"\n"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    let declares = named(&records, "T").declares.clone().or_fail()?;
    let patterns: Vec<&str> = declares
        .rules
        .as_ref()
        .map(|r| r.match_rules.iter().map(|m| m.pattern.as_str()).collect())
        .unwrap_or_default();
    expect_eq!(patterns, vec!["B/*", "A/**"]);
    expect_eq!(declares.types.keys().collect::<Vec<_>>(), vec!["first"]);
    expect_eq!(
        declares.types["first"].fields.keys().collect::<Vec<_>>(),
        vec!["when", "tags"]
    );
    expect_eq!(
        declares.types["first"].fields["when"].default,
        Some(FieldValue::Date("2026-01-02".into()))
    );
    expect_eq!(declares.types["first"].fields["tags"].many, true);
    expect_eq!(declares.source_kinds.keys().collect::<Vec<_>>(), vec!["web"]);
    expect_eq!(
        records[0]
            .declares
            .as_ref()
            .map(|d| d.fields.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["size".to_owned()])
    );
    Ok(())
}

#[gtest]
fn a_bad_part_of_tree_toml_is_left_out_and_the_rest_holds() -> Result<()> {
    let dir = graph(&[(
        "T/.tree.toml",
        "[type.good]\ncontent = \"blob\"\n\n[type.bad]\ncontent = \"blobs\"\ncomplete = [\"price\"]\n\n\
         [type.bad.fields]\nprice = { kind = \"numbr\" }\nname = { kind = \"text\" }\n\n[type]\nbroken = \"oops\"\n",
    )]);

    let records = read_graph(dir.path()).or_fail()?;

    let t = named(&records, "T");
    let declares = t.declares.clone().or_fail()?;
    expect_eq!(declares.types.keys().collect::<Vec<_>>(), vec!["good", "bad"]);
    expect_eq!(declares.types["bad"].content.is_none(), true);
    expect_eq!(declares.types["bad"].complete.clone(), vec!["price".to_owned()]);
    expect_eq!(declares.types["bad"].fields.keys().collect::<Vec<_>>(), vec!["name"]);
    let messages: Vec<&str> = t.problems.iter().map(|p| p.message.as_str()).collect();
    expect_eq!(problem_codes(t), vec!["invalid_declaration"; 3]);
    expect_that!(messages[0], contains_substring("type.bad.content"));
    expect_that!(messages[1], contains_substring("type.bad.fields.price.kind"));
    expect_that!(messages[2], contains_substring("type.broken"));
    Ok(())
}

#[gtest]
fn an_unknown_key_in_tree_toml_is_reported_and_ignored() -> Result<()> {
    let dir = graph(&[(
        "T/.tree.toml",
        "[types.x]\ndescription = \"misspelt\"\n\n[type.y]\ncomplet = [\"a\"]\n\n\
         [type.y.fields.f]\nkind = \"link\"\nappliesBelow = true\n",
    )]);

    let records = read_graph(dir.path()).or_fail()?;

    let t = named(&records, "T");
    let declares = t.declares.clone().or_fail()?;
    expect_eq!(declares.types.keys().collect::<Vec<_>>(), vec!["y"]);
    expect_eq!(declares.types["y"].fields["f"].applies_below, false);
    let messages: Vec<&str> = t.problems.iter().map(|p| p.message.as_str()).collect();
    expect_eq!(messages.len(), 3);
    expect_that!(messages[0], contains_substring("types"));
    expect_that!(messages[1], contains_substring("type.y.complet"));
    expect_that!(messages[2], contains_substring("type.y.fields.f.appliesBelow"));
    Ok(())
}

#[gtest]
fn media_type_comes_from_the_place_that_is_read() -> Result<()> {
    let dir = graph(&[
        ("Dir/.node.toml", "media_type = \"text/x-node\"\n"),
        ("Dir/Dir.xyz", "x"),
        ("Dir/Dir.xyz.toml", "media_type = \"text/x-beside\"\n"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(
        named(&records, "Dir").blob.as_ref().map(|b| b.media_type.as_str()),
        Some("text/x-node")
    );
    Ok(())
}

#[cfg(unix)]
#[gtest]
fn symlinks_are_left_out() -> Result<()> {
    let dir = graph(&[("real.txt", "x")]);
    std::os::unix::fs::symlink(dir.path().join("real.txt"), dir.path().join("link.txt")).or_fail()?;
    std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).or_fail()?;

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(names(&records), vec!["real"]);
    Ok(())
}

#[gtest]
fn built_in_keys_of_the_wrong_shape_stay_fields_and_tables_are_kept() -> Result<()> {
    let dir = graph(&[
        (
            "n.txt.toml",
            "id = 5\naliases = [\"a\", 1]\nparent = [{ path = \"X\" }]\n[trait]\nk = \"v\"\n[extra]\nn = 1\n",
        ),
        ("n.txt", "x"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    let record = named(&records, "n");
    expect_eq!(record.id, None);
    expect_eq!(record.fields.keys().collect::<Vec<_>>(), vec!["id", "aliases", "extra"]);
    expect_eq!(
        record.parent,
        Some(vec![FieldValue::Group(
            [("path".to_owned(), FieldValue::Text("X".into()))]
                .into_iter()
                .collect()
        )])
    );
    expect_eq!(record.r#trait, Some(serde_json::json!({"k": "v"})));
    Ok(())
}

#[gtest]
fn origin_is_read_as_a_part_and_a_malformed_one_stays_a_field() -> Result<()> {
    let dir = graph(&[
        (
            "a.md",
            "+++\norigin = { by = \"agent\", unconfirmed = [\"b\", \"a\"] }\n+++\nx",
        ),
        ("b.md", "+++\norigin = \"Italy\"\n+++\nx"),
        ("c.md", "+++\norigin = { by = \"robot\" }\n+++\nx"),
        ("d.md", "+++\norigin = { by = \"person\", extra = 1 }\n+++\nx"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    let origin = named(&records, "a").origin.clone().or_fail()?;
    expect_eq!(origin.by, Some(Writer::Agent));
    expect_eq!(origin.unconfirmed.into_iter().collect::<Vec<_>>(), vec!["a", "b"]);
    for name in ["b", "c", "d"] {
        let record = named(&records, name);
        expect_eq!(record.origin, None, "{name}");
        expect_that!(record.fields.contains_key("origin"), eq(true), "{name}");
    }
    let graph = Graph::load(records);
    let view = graph.view(graph.resolve(&Ref::parse("b")).or_fail()?, true);
    expect_that!(
        view.problems.iter().map(|p| p.code.clone()).collect::<Vec<_>>(),
        contains(eq(&"invalid_value".to_owned()))
    );
    Ok(())
}

#[gtest]
fn metadata_media_type_beats_the_extension() -> Result<()> {
    let dir = graph(&[("app.ts", "x"), ("app.ts.toml", "media_type = \"text/typescript\"\n")]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(
        records[1].blob.as_ref().map(|b| b.media_type.as_str()),
        Some("text/typescript")
    );
    Ok(())
}

#[gtest]
fn a_folders_metadata_may_sit_beside_its_index_file() -> Result<()> {
    let dir = graph(&[
        ("Scan/Scan.pdf", "x"),
        ("Scan/Scan.pdf.toml", "id = \"s\"\n"),
        ("Two/Two.pdf", "x"),
        ("Two/Two.pdf.toml", "id = \"beside\"\n"),
        ("Two/.node.toml", "id = \"node\"\n"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(named(&records, "Scan").id.as_deref(), Some("s"));
    expect_eq!(problem_codes(named(&records, "Scan")), Vec::<&str>::new());
    expect_eq!(named(&records, "Two").id.as_deref(), Some("node"));
    expect_eq!(problem_codes(named(&records, "Two")), vec!["files.metadata_twice"]);
    Ok(())
}

#[gtest]
fn a_markdown_blobs_text_is_what_follows_its_front_matter() -> Result<()> {
    let dir = graph(&[
        ("a.md", "+++\nid = \"a\"\n+++\nthe text\n"),
        ("b.md", "plain\n"),
        ("c.txt", "x"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;

    expect_eq!(named(&records, "a").text.as_deref(), Some("the text\n"));
    expect_eq!(named(&records, "b").text.as_deref(), Some("plain\n"));
    expect_eq!(named(&records, "c").text.as_deref(), Some("x"));
    Ok(())
}

#[gtest]
fn any_text_blob_holds_its_text_and_no_links_but_markdown_does() -> Result<()> {
    let dir = graph(&[
        ("plain.txt", "see [a](b)\n"),
        ("b.md", "x"),
        ("note.md", "see [b](b)\n"),
        ("data.bin", "see"),
    ]);

    let records = read_graph(dir.path()).or_fail()?;
    let graph = typed_graph_core::Graph::load(records.clone());

    expect_eq!(named(&records, "plain").text.as_deref(), Some("see [a](b)\n"));
    expect_eq!(named(&records, "data").text, None);
    let links = |name: &str| -> Result<usize> {
        let idx = graph.resolve(&typed_graph_core::Ref::parse(name)).or_fail()?;
        Ok(graph.view(idx, false).text_links.len())
    };
    expect_eq!(links("plain.txt")?, 0);
    expect_eq!(links("note.md")?, 1);
    Ok(())
}

#[gtest]
fn a_metadata_block_at_the_top_of_a_text_file_that_is_not_markdown_stays_in_its_text() -> Result<()> {
    let dir = graph(&[("log.txt", "+++\nid = \"x\"\n+++\nbody\n")]);

    let records = read_graph(dir.path()).or_fail()?;

    let log = named(&records, "log");
    expect_eq!(log.text.as_deref(), Some("+++\nid = \"x\"\n+++\nbody\n"));
    expect_eq!(log.id, None);
    Ok(())
}

/// The settings with these patterns.
fn ignoring(patterns: &str) -> (&'static str, String) {
    (".service/settings/.node.toml", format!("ignore = {patterns}\n"))
}

#[gtest]
fn what_the_settings_ignore_is_not_in_the_graph() -> Result<()> {
    let (path, settings) = ignoring("[\"Code/*/Workspaces/\", \"**/*.psd\", 3]");
    let dir = graph(&[
        (path, &settings),
        ("Code/Tg/README.md", "x"),
        ("Code/Tg/workspaces/a/main.rs", "x"),
        ("Code/workspaces/b.txt", "x"),
        ("Art/cover.psd", "x"),
        ("Art/cover.psd.toml", "title = \"x\"\n"),
        ("Art/cover.png", "x"),
        ("Art/cover psd/a.txt", "x"),
    ]);

    let records = read_graph(dir.path())?;

    expect_eq!(
        names(&records),
        vec![
            ".service",
            "settings",
            "Art",
            "cover psd",
            "a",
            "cover",
            "Code",
            "Tg",
            "README",
            "workspaces",
            "b"
        ]
    );
    expect_eq!(named(&records, "cover").title, None);
    Ok(())
}

#[cfg(unix)]
#[gtest]
fn an_ignored_folder_is_not_opened() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (path, settings) = ignoring("[\"Locked\"]");
    let dir = graph(&[(path, &settings), ("Locked/a.txt", "x")]);
    let locked = dir.path().join("Locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;

    let records = read_graph(dir.path());

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    expect_eq!(names(&records?), vec![".service", "settings"]);
    Ok(())
}

#[gtest]
fn the_service_tree_is_never_ignored() -> Result<()> {
    let (path, settings) = ignoring("[\"**\"]");
    let dir = graph(&[(path, &settings), ("a.txt", "x")]);

    let records = read_graph(dir.path())?;

    expect_eq!(names(&records), vec![".service", "settings"]);
    Ok(())
}

#[gtest]
fn a_note_in_its_own_folder_links_from_there() -> Result<()> {
    let dir = graph(&[
        ("A/c.md", "x"),
        ("c.md", "x"),
        ("A/Alone/Alone.md", "[up](../c.md) [self](Alone.md)"),
        ("A/plain.md", "[beside](c.md) [up](../c.md)"),
    ]);

    let graph = Graph::load(read_graph(dir.path())?);

    let links = |path: &str| -> Result<Vec<String>> {
        let view = graph.view(graph.resolve(&Ref::parse(path))?, false);
        expect_that!(view.problems, is_empty());
        Ok(view
            .text_links
            .iter()
            .map(|link| link["to"]["path"].to_string())
            .collect())
    };
    expect_eq!(links("A/Alone")?, vec!["\"A/c.md\"", "\"A/Alone/Alone.md\""]);
    expect_eq!(links("A/plain")?, vec!["\"A/c.md\"", "\"c.md\""]);
    Ok(())
}
