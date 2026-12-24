use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/things");
const CONTRACT: &str = "Purchases/Sofa from Ikea/contract.pdf";
const CONTRACT_PATH: &str = "Purchases/Sofa from Ikea/contract";
const PASSAGE_PATH: &str = "Books/Meyer-1570/Wiktenauer Version/0034_I.1v.4+I.2r.1";
const PASSAGE: &str = "Books/Meyer-1570/Wiktenauer Version/0034_I.1v.4+I.2r.1";

fn grove(dir: Option<&Path>, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_grove"));
    if let Some(dir) = dir {
        command.arg("--graph").arg(dir);
    }
    command.args(args).output().expect("grove runs")
}

fn on_fixture(args: &[&str]) -> Output {
    grove(Some(Path::new(FIXTURE)), args)
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON document")
}

fn stderr_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stderr).expect("stderr is one JSON document")
}

fn children_paths(view: &Value) -> Vec<String> {
    view["children"]
        .as_array()
        .expect("children")
        .iter()
        .map(|c| c["path"].as_str().expect("path").to_owned())
        .collect()
}

#[gtest]
fn get_a_blob_with_its_metadata() {
    let output = on_fixture(&["get", CONTRACT]);

    let view = stdout_json(&output);
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(view["content"]["mediaType"], json!("application/pdf"));
    expect_eq!(view["content"]["extension"], json!("pdf"));
    expect_eq!(view["id"], json!("contract-1"));
    expect_eq!(view["fields"]["signed"], json!("2026-03-01"));
    expect_eq!(
        view["resolved"],
        json!({"name": "agreement", "from": "parent", "declaredAt": "Purchases"})
    );
    expect_eq!(view["missing"], json!(["parties"]));
    expect_eq!(view["parent"], json!([{"to": {"path": "Purchases/Sofa from Ikea"}}]));
}

#[gtest]
fn get_by_id_gives_the_same_record() {
    let by_path = stdout_json(&on_fixture(&["get", CONTRACT]));

    let by_id = stdout_json(&on_fixture(&["get", "id:contract-1"]));

    expect_eq!(by_id, by_path);
}

#[gtest]
fn output_is_pretty_printed_with_a_trailing_newline() {
    let output = on_fixture(&["get", CONTRACT]);

    let text = String::from_utf8(output.stdout).expect("UTF-8");
    expect_that!(text, starts_with("{\n  \""));
    expect_that!(text, ends_with("}\n"));
}

#[gtest]
fn get_a_blob_with_children() {
    let view = stdout_json(&on_fixture(&["get", "Books/Meyer-1570"]));

    expect_eq!(view["content"]["mediaType"], json!("text/markdown"));
    expect_eq!(view["resolved"]["name"], json!("blob"));
    expect_eq!(
        children_paths(&view),
        vec!["Books/Meyer-1570/Fighting", "Books/Meyer-1570/Wiktenauer Version"]
    );
}

#[gtest]
fn get_a_passage_shows_its_front_matter() {
    let view = stdout_json(&on_fixture(&["get", PASSAGE]));

    expect_eq!(view["id"], json!("passage-1"));
    expect_eq!(view["type"], json!("passage"));
    expect_eq!(view["fields"]["folio"], json!({"kept": "text", "value": "1v"}));
    expect_eq!(view["fields"]["line"], json!({"kept": "number", "value": 4}));
}

#[gtest]
fn get_shows_declarations_interpreted() {
    let view = stdout_json(&on_fixture(&["get", "Purchases"]));

    expect_eq!(view["resolved"]["name"], json!("container"));
    expect_eq!(view["declares"]["rules"], json!({"children": "purchase"}));
    expect_eq!(
        view["declares"]["types"]["purchase"],
        json!({"content": "none", "children": "agreement"})
    );
    expect_eq!(
        view["declares"]["types"]["agreement"]["complete"],
        json!(["signed", "parties"])
    );
    expect_eq!(
        view["declares"]["types"]["agreement"]["fields"]["parties"],
        json!({"kind": "text", "many": true})
    );
}

#[gtest]
fn an_agreement_without_metadata_is_incomplete() {
    let view = stdout_json(&on_fixture(&["get", "Purchases/Sofa from Ikea/receipt"]));

    expect_eq!(view["resolved"]["name"], json!("agreement"));
    expect_eq!(view["missing"], json!(["signed", "parties"]));
}

#[gtest]
fn the_passage_shows_who_quotes_it() {
    let view = stdout_json(&on_fixture(&["get", PASSAGE]));

    expect_eq!(
        view["inverses"]["quoted in"][0]["from"]["path"],
        json!("Books/Meyer-1570/Fighting/Fight Timeline")
    );
    expect_eq!(view["inverses"]["quoted in"][0]["field"], json!("quotes"));
}

#[gtest]
fn the_note_shows_its_stored_and_text_links() {
    let view = stdout_json(&on_fixture(&["get", "Books/Meyer-1570/Fighting/Fight Timeline"]));

    expect_eq!(view["resolved"]["name"], json!("note"));
    expect_eq!(view["fields"]["quotes"], json!([{"to": {"path": PASSAGE_PATH}}]));
    expect_eq!(
        view["textLinks"],
        json!([{"to": {"path": format!("{PASSAGE_PATH}.md")}}, {"to": {"name": "Meyer-1570"}}])
    );
    expect_eq!(view["problems"], json!([]));
}

#[gtest]
fn the_settings_name_the_link_forms() {
    let view = stdout_json(&on_fixture(&["get", ".service/settings"]));

    expect_eq!(view["fields"]["links"], json!(["markdown", "wikilink"]));
    expect_eq!(view["problems"], json!([]));
}

#[gtest]
fn describe_lists_the_types_with_where_they_are_declared() {
    let place = stdout_json(&on_fixture(&["describe", "Purchases"]));

    expect_eq!(place["node"]["path"], json!("Purchases"));
    expect_eq!(place["types"]["purchase"]["declaredAt"], json!("Purchases"));
    expect_eq!(place["types"]["agreement"]["type"]["content"], json!("blob"));
    expect_eq!(place["children"], json!({"container": "purchase", "blob": "purchase"}));
    expect_eq!(place["rules"], json!([]));
    expect_eq!(place["imports"], json!([]));
}

#[gtest]
fn describe_has_the_places_keys_in_camel_case() {
    let place = stdout_json(&on_fixture(&["describe", "Purchases"]));

    let mut keys: Vec<&str> = place
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    expect_eq!(
        keys,
        vec!["children", "fields", "imports", "node", "rules", "sourceKinds", "types"]
    );
}

#[gtest]
fn describe_without_a_ref_describes_the_root() {
    let place = stdout_json(&on_fixture(&["describe"]));

    expect_eq!(place["node"]["path"], json!(""));
    expect_eq!(place["types"], json!({}));
    expect_eq!(place["children"], json!({"container": "container", "blob": "blob"}));
}

#[gtest]
fn tree_leaves_the_service_tree_out_unless_asked() {
    let without = stdout_json(&on_fixture(&["tree", "--depth", "1"]));
    let with = stdout_json(&on_fixture(&["tree", "--depth", "1", "--service"]));

    let paths = |tree: &Value| -> Vec<String> {
        tree["children"]
            .as_array()
            .expect("children")
            .iter()
            .map(|c| c["record"]["path"].as_str().expect("path").to_owned())
            .collect()
    };
    expect_eq!(paths(&without), vec!["Books", "Clash", "Purchases", "Systems"]);
    expect_eq!(paths(&with), vec![".service", "Books", "Clash", "Purchases", "Systems"]);
    expect_eq!(without["children"][0]["children"], json!([]));
    expect_eq!(with["record"]["path"], json!(""));
}

#[gtest]
fn check_reports_problems_and_incomplete_records_and_exits_0() {
    let output = on_fixture(&["check"]);

    let report = stdout_json(&output);
    let found: Vec<(&str, &str)> = report["problems"]
        .as_array()
        .expect("problems")
        .iter()
        .map(|p| {
            (
                p["record"]["path"].as_str().expect("path"),
                p["problem"]["code"].as_str().expect("code"),
            )
        })
        .collect();
    let incomplete: Vec<&str> = report["incomplete"]
        .as_array()
        .expect("incomplete")
        .iter()
        .map(|i| i["record"]["path"].as_str().expect("path"))
        .collect();
    expect_eq!(output.status.code(), Some(0));
    expect_that!(found, contains(eq(&("Clash/Sofa Bed", "duplicate_key"))));
    expect_that!(found, contains(eq(&("Clash/Sofa_Bed", "duplicate_key"))));
    expect_that!(
        found,
        contains(eq(&("Systems/Media/Image pipeline/Mistyped", "misplaced")))
    );
    expect_that!(incomplete, contains(eq(&"Purchases/Sofa from Ikea/receipt")));
}

#[gtest]
fn an_unknown_record_is_refused_with_exit_4() {
    let output = on_fixture(&["get", "Nope"]);

    expect_eq!(output.status.code(), Some(4));
    expect_eq!(output.stdout.len(), 0);
    expect_eq!(stderr_json(&output)["code"], json!("not_found"));
}

#[gtest]
fn two_matches_by_key_are_refused_with_exit_3() {
    let output = on_fixture(&["get", "Clash/SOFA_BED"]);

    expect_eq!(output.status.code(), Some(3));
    expect_eq!(output.stdout.len(), 0);
    expect_eq!(stderr_json(&output)["code"], json!("ambiguous"));
}

#[gtest]
fn no_graph_exits_6() {
    let dir = TempDir::new().expect("a temp dir");

    let output = Command::new(env!("CARGO_BIN_EXE_grove"))
        .current_dir(dir.path())
        .args(["get", ""])
        .output()
        .expect("grove runs");

    expect_eq!(output.status.code(), Some(6));
    expect_that!(
        String::from_utf8_lossy(&output.stderr),
        starts_with("grove: no graph.toml")
    );
}

#[gtest]
fn the_graph_is_found_by_walking_up() {
    let nested = Path::new(FIXTURE).join("Books");

    let output = Command::new(env!("CARGO_BIN_EXE_grove"))
        .current_dir(nested)
        .args(["get", "Purchases"])
        .output()
        .expect("grove runs");

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(stdout_json(&output)["path"], json!("Purchases"));
}

#[gtest]
fn get_without_a_ref_is_a_usage_error() {
    let output = on_fixture(&["get"]);

    expect_eq!(output.status.code(), Some(2));
}

/// A graph with the root alone, which tests write to.
fn empty_graph() -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    fs::write(dir.path().join("graph.toml"), "format = \"0.1\"\n").expect("graph.toml");
    dir
}

/// Runs `grove` on a graph with `input` on stdin.
fn grove_with_input(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_grove"))
        .arg("--graph")
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("grove runs");
    // It fails when a wrong command line has ended `grove` before it read anything, and then the output says so.
    let _ = child.stdin.take().expect("stdin is piped").write_all(input.as_bytes());
    child.wait_with_output().expect("grove finishes")
}

#[gtest]
fn get_shows_the_revision() {
    let view = stdout_json(&on_fixture(&["get", CONTRACT]));

    expect_that!(view["revision"].as_str().unwrap_or_default(), starts_with("sha256:"));
}

#[gtest]
fn get_prints_the_file_of_a_file_a_note_and_a_folder() {
    let fixture = fs::canonicalize(FIXTURE).expect("the fixture");
    let file = |path: &str| json!(fixture.join(path).to_string_lossy().trim_end_matches('/'));

    let blob = stdout_json(&on_fixture(&["get", CONTRACT]));
    let note = stdout_json(&on_fixture(&["get", "Books/Meyer-1570/Fighting/Fight Timeline"]));
    let folder = stdout_json(&on_fixture(&["get", "Books/Meyer-1570"]));
    let root = stdout_json(&on_fixture(&["get", ""]));

    expect_eq!(blob["file"], file("Purchases/Sofa from Ikea/contract.pdf"));
    expect_eq!(note["file"], file("Books/Meyer-1570/Fighting/Fight Timeline.md"));
    expect_eq!(folder["file"], file("Books/Meyer-1570"));
    expect_eq!(root["file"], file(""));
}

#[gtest]
fn apply_writes_what_the_edits_say_and_prints_what_changed() {
    let dir = empty_graph();
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "My laptop"}}]"#;

    let output = grove_with_input(dir.path(), &["apply"], edits);

    let applied = stdout_json(&output);
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(applied["changed"][0]["path"], json!("Laptop"));
    expect_eq!(applied["rewritten"], json!([]));
    expect_eq!(
        fs::read_to_string(dir.path().join("Laptop/.node.toml")).ok(),
        Some("title = \"My laptop\"\n".to_owned())
    );
    let mut got = stdout_json(&grove(Some(dir.path()), &["get", "Laptop"]));
    // Only `get` says where the record is on disk.
    got.as_object_mut().expect("a record").remove("file");
    expect_eq!(got, applied["changed"][0]);
}

#[gtest]
fn apply_declares_a_type_and_creates_a_record_of_it() {
    let dir = empty_graph();
    let edits = r#"[
        {"set": {"path": ""}, "field": "declares.types.task", "value": {"fields": {"due": {"kind": "date"}}}},
        {"create": {"under": {"path": ""}, "name": "Ship", "type": "task", "fields": {"due": "2026-12-01"}}}
    ]"#;

    let output = grove_with_input(dir.path(), &["apply"], edits);

    expect_eq!(output.status.code(), Some(0));
    let place = stdout_json(&grove(Some(dir.path()), &["describe"]));
    expect_that!(place["types"].to_string(), contains_substring("task"));
    let got = stdout_json(&grove(Some(dir.path()), &["get", "Ship"]));
    expect_eq!(got["fields"]["due"], json!("2026-12-01"));
    expect_eq!(
        fs::read_to_string(dir.path().join(".tree.toml")).ok(),
        Some("[type.task]\n\n[type.task.fields]\ndue = { kind = \"date\" }\n".to_owned())
    );
}

#[gtest]
fn apply_dry_run_answers_and_writes_nothing() {
    let dir = empty_graph();
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop"}}]"#;

    let output = grove_with_input(dir.path(), &["apply", "--dry-run"], edits);

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(stdout_json(&output)["changed"][0]["path"], json!("Laptop"));
    expect_that!(dir.path().join("Laptop").exists(), eq(false));
    expect_that!(dir.path().join(".typed-graph").exists(), eq(false));
}

#[gtest]
fn edits_that_are_not_edits_exit_2() {
    let dir = empty_graph();

    let not_json = grove_with_input(dir.path(), &["apply"], "[{");
    let not_an_edit = grove_with_input(dir.path(), &["apply"], r#"[{"merge": {"path": "A"}}]"#);
    let bad_flag = grove_with_input(dir.path(), &["apply", "--revision", "Laptop"], "[]");

    expect_eq!(not_json.status.code(), Some(2));
    expect_that!(
        String::from_utf8_lossy(&not_json.stderr),
        starts_with("grove: the edits are not valid")
    );
    expect_eq!(not_an_edit.status.code(), Some(2));
    expect_eq!(bad_flag.status.code(), Some(2));
    expect_that!(not_json.stdout.is_empty(), eq(true));
}

#[gtest]
fn a_refusal_is_printed_on_stderr_with_exit_3_or_4() {
    let dir = empty_graph();
    let unknown = r#"[{"set": {"path": ""}, "field": "nothing", "value": 1}]"#;
    let missing = r#"[{"identify": {"path": "Nowhere"}}]"#;

    let refused = grove_with_input(dir.path(), &["apply"], unknown);
    let not_found = grove_with_input(dir.path(), &["apply"], missing);

    expect_eq!(refused.status.code(), Some(3));
    expect_that!(refused.stdout.is_empty(), eq(true));
    let body = stderr_json(&refused);
    expect_eq!(body["code"], json!("unknown_field"));
    expect_eq!(body["edit"], json!(0));
    expect_eq!(not_found.status.code(), Some(4));
    expect_eq!(stderr_json(&not_found)["code"], json!("not_found"));
}

#[gtest]
fn a_stale_revision_is_a_conflict_and_the_current_one_passes() {
    let dir = empty_graph();
    let create = r#"[{"create": {"under": {"path": ""}, "name": "Laptop"}}]"#;
    let revision = stdout_json(&grove_with_input(dir.path(), &["apply"], create))["changed"][0]["revision"]
        .as_str()
        .expect("a revision")
        .to_owned();
    let edit = r#"[{"set": {"path": "Laptop"}, "field": "title", "value": "New"}]"#;

    let stale = grove_with_input(dir.path(), &["apply", "--revision", "Laptop=sha256:00"], edit);
    let current = grove_with_input(
        dir.path(),
        &["apply", "--revision", &format!("Laptop={revision}")],
        edit,
    );

    expect_eq!(stale.status.code(), Some(3));
    expect_eq!(stderr_json(&stale)["code"], json!("conflict"));
    expect_eq!(current.status.code(), Some(0));
}

#[gtest]
fn a_command_finishes_an_interrupted_apply_first() {
    let dir = empty_graph();
    let state = dir.path().join(".typed-graph");
    fs::create_dir_all(&state).expect("state folder");
    fs::write(dir.path().join(".note.md.1.tmp"), "text\n").expect("temp file");
    fs::write(
        state.join("journal.json"),
        r#"[{"rename": [".note.md.1.tmp", "note.md"]}]"#,
    )
    .expect("journal");

    let output = grove(Some(dir.path()), &["get", "note"]);

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(stdout_json(&output)["path"], json!("note"));
    expect_that!(state.join("journal.json").exists(), eq(false));
}

#[gtest]
fn a_journal_that_cannot_be_read_exits_1() {
    let dir = empty_graph();
    let state = dir.path().join(".typed-graph");
    fs::create_dir_all(&state).expect("state folder");
    fs::write(state.join("journal.json"), "not json").expect("journal");

    let output = grove(Some(dir.path()), &["get", ""]);

    expect_eq!(output.status.code(), Some(1));
    expect_that!(
        String::from_utf8_lossy(&output.stderr),
        contains_substring("journal.json")
    );
    expect_that!(state.join("journal.json").exists(), eq(true));
}

fn paths_of(views: &Value) -> Vec<&str> {
    views
        .as_array()
        .expect("an array")
        .iter()
        .map(|view| view["path"].as_str().expect("path"))
        .collect()
}

#[gtest]
fn query_prints_the_views_of_the_records_it_matches() {
    let output = on_fixture(&["query", "where type = agreement and signed is set order by path"]);

    let found = stdout_json(&output);
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(paths_of(&found), vec![CONTRACT_PATH]);
    expect_eq!(found[0]["id"], json!("contract-1"));
    expect_eq!(found[0]["missing"], json!(["parties"]));
}

#[gtest]
fn query_reads_today_from_the_clock_and_scope_limits_it() {
    let output = on_fixture(&["query", "where signed < today", "--scope", "Purchases"]);

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(paths_of(&stdout_json(&output)), vec![CONTRACT_PATH]);
    let outside = on_fixture(&["query", "where signed < today", "--scope", "Books"]);
    expect_eq!(stdout_json(&outside), json!([]));
}

#[gtest]
fn query_leaves_the_service_tree_out_unless_asked() {
    let without = on_fixture(&["query", "where name = settings"]);
    let with = on_fixture(&["query", "where name = settings", "--service"]);

    expect_eq!(stdout_json(&without), json!([]));
    expect_eq!(paths_of(&stdout_json(&with)), vec![".service/settings"]);
}

#[gtest]
fn search_prints_the_best_match_first() {
    let output = on_fixture(&["search", "passage", "--type", "passage"]);

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(paths_of(&stdout_json(&output)), vec![PASSAGE]);
    let by_words = on_fixture(&["search", "meyer text"]);
    expect_eq!(paths_of(&stdout_json(&by_words)), vec!["Books/Meyer-1570"]);
}

#[gtest]
fn search_leaves_out_a_replaced_record_unless_asked() {
    let dir = empty_graph();
    let edits = r#"[
        {"create": {"under": {"path": ""}, "name": "Old", "title": "memo"}},
        {"create": {"under": {"path": ""}, "name": "New", "title": "memo",
            "fields": {"replaces": [{"to": {"path": "Old"}}]}}}
    ]"#;
    grove_with_input(dir.path(), &["apply"], edits);

    let current = grove(Some(dir.path()), &["search", "memo"]);
    let all = grove(Some(dir.path()), &["search", "memo", "--replaced"]);

    expect_eq!(paths_of(&stdout_json(&current)), vec!["New"]);
    expect_eq!(paths_of(&stdout_json(&all)), vec!["New", "Old"]);
}

#[gtest]
fn no_match_is_an_empty_array_and_exit_0() {
    let query = on_fixture(&["query", "where name = nothing_like_this"]);
    let search = on_fixture(&["search", "nothing_like_this"]);

    expect_eq!(query.status.code(), Some(0));
    expect_eq!(stdout_json(&query), json!([]));
    expect_eq!(search.status.code(), Some(0));
    expect_eq!(stdout_json(&search), json!([]));
}

#[gtest]
fn a_query_that_does_not_parse_is_json_on_stderr_with_exit_3() {
    let output = on_fixture(&["query", "where name ="]);

    expect_eq!(output.status.code(), Some(3));
    expect_eq!(output.stdout, Vec::<u8>::new());
    expect_eq!(
        stderr_json(&output),
        json!({
            "code": "invalid_query",
            "message": "at character 13: expected a value, found the end of the query"
        })
    );
}

#[gtest]
fn a_query_for_what_is_not_read_yet_is_unsupported_with_exit_3() {
    let output = on_fixture(&["query", "where is workable"]);

    expect_eq!(output.status.code(), Some(3));
    expect_eq!(output.stdout, Vec::<u8>::new());
    expect_eq!(stderr_json(&output)["code"], json!("unsupported"));
}

#[gtest]
fn a_scope_that_names_nothing_exits_4_and_two_records_exit_3() {
    let nothing = on_fixture(&["query", "", "--scope", "Nowhere"]);
    let several = on_fixture(&["search", "x", "--scope", "Clash/sofa_bed"]);

    expect_eq!(nothing.status.code(), Some(4));
    expect_eq!(stderr_json(&nothing)["code"], json!("not_found"));
    expect_eq!(several.status.code(), Some(3));
    expect_eq!(stderr_json(&several)["code"], json!("ambiguous"));
}

/// A copy of the fixture, which a test may write to.
fn fixture_copy() -> TempDir {
    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("a folder");
        for entry in fs::read_dir(from).expect("a readable folder") {
            let entry = entry.expect("an entry");
            let target = to.join(entry.file_name());
            if entry.file_type().expect("a file type").is_dir() {
                copy(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).expect("a copied file");
            }
        }
    }
    let dir = TempDir::new().expect("a temp dir");
    copy(Path::new(FIXTURE), dir.path());
    dir
}

#[gtest]
fn apply_moves_a_folder_and_the_old_path_still_finds_it() {
    let dir = fixture_copy();
    let edits = r#"[{"move": {"path": "Purchases/Sofa from Ikea"}, "to": {"path": "Purchases"}, "name": "Couch"}]"#;

    let output = grove_with_input(dir.path(), &["apply"], edits);

    let applied = stdout_json(&output);
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(applied["changed"][0]["path"], json!("Purchases/Couch"));
    expect_eq!(applied["changed"][0]["aliases"], json!(["Purchases/Sofa from Ikea"]));
    expect_that!(dir.path().join("Purchases/Couch/contract.pdf").is_file(), eq(true));
    expect_that!(dir.path().join("Purchases/Sofa from Ikea").exists(), eq(false));
    let by_old_path = stdout_json(&grove(Some(dir.path()), &["get", "Purchases/Sofa from Ikea/contract"]));
    expect_eq!(by_old_path["path"], json!("Purchases/Couch/contract"));
}

#[gtest]
fn apply_as_an_agent_lists_what_it_wrote_until_a_person_confirms_it() {
    let dir = empty_graph();
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "A laptop"}}]"#;

    let created = grove_with_input(dir.path(), &["apply", "--as", "agent"], edits);
    let unchecked = grove(Some(dir.path()), &["query", "where origin.unconfirmed = title"]);

    expect_eq!(created.status.code(), Some(0));
    expect_eq!(
        stdout_json(&created)["changed"][0]["origin"],
        json!({"by": "agent", "unconfirmed": ["title"]})
    );
    expect_eq!(paths_of(&stdout_json(&unchecked)), vec!["Laptop"]);

    let confirmed = grove_with_input(
        dir.path(),
        &["apply", "--as", "person"],
        r#"[{"confirm": {"path": "Laptop"}, "field": "title"}]"#,
    );
    let left = grove(Some(dir.path()), &["query", "where origin.unconfirmed = title"]);

    expect_eq!(stdout_json(&confirmed)["changed"][0]["origin"], json!({"by": "agent"}));
    expect_eq!(stdout_json(&left), json!([]));
}

#[gtest]
fn confirm_without_being_a_person_is_refused_and_an_edit_never_writes_origin() {
    let dir = empty_graph();
    grove_with_input(
        dir.path(),
        &["apply", "--as", "agent"],
        r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "T"}}]"#,
    );

    let unasked = grove_with_input(dir.path(), &["apply"], r#"[{"confirm": {"path": "Laptop"}}]"#);
    let written = grove_with_input(
        dir.path(),
        &["apply", "--as", "person"],
        r#"[{"set": {"path": "Laptop"}, "field": "origin", "value": {"by": "person"}}]"#,
    );
    let import = grove_with_input(dir.path(), &["apply", "--as", "import"], "[]");

    expect_eq!(unasked.status.code(), Some(3));
    expect_eq!(stderr_json(&unasked)["code"], json!("writes_origin"));
    expect_eq!(written.status.code(), Some(3));
    expect_eq!(stderr_json(&written)["code"], json!("writes_origin"));
    expect_eq!(import.status.code(), Some(2));
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// A folder with a graph whose settings turn `commit` on.
fn committing_graph() -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    fs::write(dir.path().join("graph.toml"), "format = \"0.1\"\n").expect("graph.toml");
    fs::create_dir_all(dir.path().join(".service/settings")).expect("settings folder");
    fs::write(dir.path().join(".service/settings/.node.toml"), "commit = true\n").expect("settings");
    dir
}

#[gtest]
fn apply_commits_with_the_author_and_reason_given() {
    let dir = committing_graph();
    git(dir.path(), &["init", "--quiet"]);
    for (key, value) in [
        ("user.name", "Committer"),
        ("user.email", "committer@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(dir.path(), &["config", key, value]);
    }
    git(dir.path(), &["add", "--all"]);
    git(dir.path(), &["commit", "--quiet", "-m", "Start"]);
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "A laptop"}}]"#;

    let output = grove_with_input(
        dir.path(),
        &[
            "apply",
            "--author",
            "Robot <robot@example.com>",
            "--reason",
            "Add a laptop",
        ],
        edits,
    );

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(output.stderr, b"");
    expect_eq!(
        git(dir.path(), &["log", "-1", "--format=%s|%an|%ae"]),
        "Add a laptop|Robot|robot@example.com\n"
    );
    expect_eq!(
        git(dir.path(), &["show", "--name-only", "--format="]),
        "Laptop/.node.toml\n"
    );
}

#[gtest]
fn apply_outside_a_repository_prints_the_answer_and_warns() {
    let dir = committing_graph();
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "A laptop"}}]"#;

    let output = grove_with_input(dir.path(), &["apply"], edits);

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(stdout_json(&output)["changed"][0]["name"], json!("Laptop"));
    expect_that!(
        String::from_utf8_lossy(&output.stderr),
        starts_with("grove: the change is written but not committed: ")
    );
}

/// Every file under `dir` with its content, by path from `dir`.
fn snapshot(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, found: &mut std::collections::BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(base, &path, found);
            } else {
                let name = path
                    .strip_prefix(base)
                    .expect("under base")
                    .to_string_lossy()
                    .into_owned();
                found.insert(name, fs::read(&path).expect("a file"));
            }
        }
    }
    let mut found = Default::default();
    walk(dir, dir, &mut found);
    found
}

#[gtest]
fn init_makes_a_folder_with_files_a_graph_and_changes_nothing_else() {
    let dir = TempDir::new().expect("a temp dir");
    fs::create_dir(dir.path().join("Sub")).expect("a subfolder");
    fs::write(dir.path().join("notes.md"), "Some notes.\n").expect("a file");
    fs::write(dir.path().join("Sub/idea.md"), "An idea.\n").expect("a file");
    let before = snapshot(dir.path());

    let output = Command::new(env!("CARGO_BIN_EXE_grove"))
        .arg("init")
        .arg(dir.path())
        .output()
        .expect("grove runs");

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(output.stdout, grove(Some(dir.path()), &["check"]).stdout);
    let mut expected = before;
    expected.insert("graph.toml".to_owned(), b"format = \"0.1\"\n".to_vec());
    expect_eq!(snapshot(dir.path()), expected);
    let got = stdout_json(&grove(Some(dir.path()), &["get", "Sub/idea"]));
    expect_eq!(got["path"], json!("Sub/idea"));
}

#[gtest]
fn init_without_a_folder_makes_the_current_folder_a_graph() {
    let dir = TempDir::new().expect("a temp dir");

    let output = Command::new(env!("CARGO_BIN_EXE_grove"))
        .current_dir(dir.path())
        .arg("init")
        .output()
        .expect("grove runs");

    expect_eq!(output.status.code(), Some(0));
    expect_eq!(
        fs::read_to_string(dir.path().join("graph.toml")).ok(),
        Some("format = \"0.1\"\n".to_owned())
    );
}

#[gtest]
fn init_on_a_graph_exits_1_and_leaves_it_alone() {
    let dir = TempDir::new().expect("a temp dir");
    fs::write(dir.path().join("graph.toml"), "format = \"0.1\"\ntitle = \"Mine\"\n").expect("graph.toml");

    let output = grove(None, &["init", &dir.path().to_string_lossy()]);

    expect_eq!(output.status.code(), Some(1));
    expect_that!(
        String::from_utf8_lossy(&output.stderr),
        starts_with(format!(
            "grove: cannot write {}",
            dir.path().join("graph.toml").display()
        ))
    );
    expect_eq!(
        fs::read_to_string(dir.path().join("graph.toml")).ok(),
        Some("format = \"0.1\"\ntitle = \"Mine\"\n".to_owned())
    );
}

#[gtest]
fn an_extension_runs_with_the_arguments_and_variables_and_its_exit_code() {
    use std::os::unix::fs::PermissionsExt;
    let work = TempDir::new().expect("a temp dir");
    let graph = work.path().join("g");
    fs::create_dir(&graph).expect("a folder");
    fs::write(graph.join("graph.toml"), "format = \"0.1\"\n").expect("graph.toml");
    let bin = TempDir::new().expect("a temp dir");
    let record = work.path().join("record");
    let script = bin.path().join("grove-probe");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n{{ echo \"$@\"; echo \"$GROVE_ROOT\"; echo \"$GROVE_BIN\"; echo \"$GROVE_API\"; }} > '{}'\n\
             cat | \"$GROVE_BIN\" --graph \"$GROVE_ROOT\" apply\nexit 7\n",
            record.display()
        ),
    )
    .expect("a script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
    let path = std::env::join_paths(
        std::iter::once(bin.path().to_owned())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())),
    )
    .expect("a PATH");
    let edits = r#"[{"create": {"under": {"path": ""}, "name": "Laptop", "title": "My laptop"}}]"#;

    let mut child = Command::new(env!("CARGO_BIN_EXE_grove"))
        .current_dir(work.path())
        .env("PATH", path)
        .args(["--graph", "g", "probe", "--flag", "x"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("grove runs");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(edits.as_bytes())
        .expect("the edits are written");
    let output = child.wait_with_output().expect("grove finishes");

    expect_eq!(output.status.code(), Some(7));
    expect_eq!(stdout_json(&output)["changed"][0]["path"], json!("Laptop"));
    expect_that!(graph.join("Laptop/.node.toml").is_file(), eq(true));
    let recorded = fs::read_to_string(&record).expect("the record");
    let lines: Vec<&str> = recorded.lines().collect();
    expect_eq!(lines[0], "--flag x");
    expect_that!(Path::new(lines[1]).is_absolute(), eq(true));
    expect_eq!(
        fs::canonicalize(lines[1]).expect("GROVE_ROOT exists"),
        fs::canonicalize(&graph).expect("the graph")
    );
    expect_eq!(lines[2], env!("CARGO_BIN_EXE_grove"));
    expect_eq!(lines[3], "0.1");
}

#[gtest]
fn an_unknown_command_exits_2() {
    let dir = empty_graph();

    let output = grove(Some(dir.path()), &["no-such-extension-xyz"]);

    expect_eq!(output.status.code(), Some(2));
    expect_eq!(
        String::from_utf8_lossy(&output.stderr),
        "grove: \"no-such-extension-xyz\" is not a grove command, and there is no grove-no-such-extension-xyz beside grove or on the PATH; see grove --help\n"
    );
}

/// A copy of `grove` in a folder of its own, with a `grove-probe` beside it that prints `beside`.
fn grove_with_probe_beside() -> TempDir {
    use std::os::unix::fs::PermissionsExt;
    let home = TempDir::new().expect("a temp dir");
    let copy = home.path().join("grove");
    fs::copy(env!("CARGO_BIN_EXE_grove"), &copy).expect("a copy of grove");
    let probe = home.path().join("grove-probe");
    fs::write(&probe, "#!/bin/sh\necho beside\n").expect("a script");
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).expect("executable");
    home
}

#[gtest]
fn an_extension_beside_grove_runs_without_the_path() {
    let home = grove_with_probe_beside();
    let graph = empty_graph();

    let output = Command::new(home.path().join("grove"))
        .arg("--graph")
        .arg(graph.path())
        .arg("probe")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("grove runs");

    expect_eq!(String::from_utf8_lossy(&output.stdout), "beside\n");
}

#[gtest]
fn an_extension_is_found_beside_the_grove_a_link_points_to() {
    let home = grove_with_probe_beside();
    let links = TempDir::new().expect("a temp dir");
    std::os::unix::fs::symlink(home.path().join("grove"), links.path().join("grove")).expect("a link");
    let graph = empty_graph();

    let output = Command::new(links.path().join("grove"))
        .arg("--graph")
        .arg(graph.path())
        .arg("probe")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("grove runs");

    expect_eq!(String::from_utf8_lossy(&output.stdout), "beside\n");
}
