//! Stored links, text links and inverses, through the public API.

use googletest::prelude::*;
use indexmap::IndexMap;
use serde_json::json;
use typed_graph_core::{BlobInfo, Declarations, FieldDecl, FieldKind, FieldValue, Graph, RecordInput, Ref, TypeDecl};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn note(home: usize, name: &str, text: &str) -> RecordInput {
    let blob = BlobInfo {
        media_type: "text/markdown".into(),
        extension: "md".into(),
        size: 0,
        hash: String::new(),
    };
    RecordInput {
        blob: Some(blob),
        text: Some(text.to_owned()),
        ..record(home, name)
    }
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn root(declares: Option<Declarations>) -> RecordInput {
    RecordInput {
        name: "root".into(),
        declares,
        ..Default::default()
    }
}

fn with_field(mut input: RecordInput, name: &str, value: FieldValue) -> RecordInput {
    input.fields.insert(name.to_owned(), value);
    input
}

fn typed(mut input: RecordInput, type_name: &str) -> RecordInput {
    input.r#type = Some(type_name.to_owned());
    input
}

/// The settings record, with the link forms it names.
fn settings(forms: &[&str]) -> Vec<RecordInput> {
    let links = FieldValue::Many(forms.iter().map(|form| text(form)).collect());
    vec![record(0, ".service"), with_field(record(1, "settings"), "links", links)]
}

fn view(graph: &Graph, path: &str) -> typed_graph_core::RecordView {
    graph.view(graph.resolve(&Ref::parse(path)).expect("the record exists"), true)
}

fn codes(graph: &Graph, path: &str) -> Vec<(String, Option<String>)> {
    view(graph, path)
        .problems
        .iter()
        .map(|p| (p.code.clone(), p.field.clone()))
        .collect()
}

/// The text links as read: a path as `p`, a name as `name:n`.
fn text_links(graph: &Graph, path: &str) -> Vec<String> {
    let links = view(graph, path).text_links;
    links
        .iter()
        .filter_map(
            |link| match (link["to"]["path"].as_str(), link["to"]["name"].as_str()) {
                (Some(path), _) => Some(path.to_owned()),
                (_, Some(name)) => Some(format!("name:{name}")),
                _ => None,
            },
        )
        .collect()
}

fn link_field(many: bool, inverse: Option<&str>, to: Option<&[&str]>) -> FieldDecl {
    FieldDecl {
        many,
        inverse: inverse.map(str::to_owned),
        to: to.map(|types| types.iter().map(|t| (*t).to_owned()).collect()),
        ..FieldDecl::of_kind(FieldKind::Link)
    }
}

fn declaring(fields: &[(&str, FieldDecl)], types: &[&str]) -> Declarations {
    let types: IndexMap<String, TypeDecl> = types
        .iter()
        .map(|name| ((*name).to_owned(), TypeDecl::default()))
        .collect();
    let fields = fields
        .iter()
        .map(|(name, decl)| ((*name).to_owned(), decl.clone()))
        .collect();
    Declarations {
        types,
        fields,
        ..Default::default()
    }
}

#[gtest]
fn stored_links_that_lead_nowhere_or_everywhere_are_reported() {
    let related = FieldValue::Many(vec![text("Gone"), text("id:nope"), text("Dup"), text("Fine")]);
    let graph = Graph::load(vec![
        root(None),
        RecordInput {
            related: Some(vec![text("Gone"), text("id:nope"), text("Fine")]),
            ..record(0, "A")
        },
        record(0, "Fine"),
        with_field(record(0, "B"), "x", related),
    ]);

    expect_eq!(
        codes(&graph, "A"),
        vec![
            ("broken_link".to_owned(), Some("related".to_owned())),
            ("broken_link".to_owned(), Some("related".to_owned()))
        ]
    );
    // B's `x` isn't declared, so it holds no links.
    expect_eq!(
        codes(&graph, "B"),
        vec![("unknown_field".to_owned(), Some("x".to_owned()))]
    );
}

#[gtest]
fn a_name_that_two_records_share_is_ambiguous_and_a_link_to_the_wrong_type_is_wrong() {
    let field = link_field(true, None, Some(&["thing"]));
    let declares = declaring(&[("refs", field)], &["thing", "other"]);
    let refs = FieldValue::Many(vec![text("Thing"), text("Elsewhere/Thing"), text("Nope/Other")]);
    let graph = Graph::load(vec![
        root(Some(declares)),
        typed(record(0, "Thing"), "thing"),
        record(0, "Elsewhere"),
        typed(record(2, "Thing"), "thing"),
        record(0, "Nope"),
        typed(record(4, "Other"), "other"),
        with_field(record(0, "From"), "refs", refs),
    ]);

    expect_eq!(
        codes(&graph, "From"),
        vec![("wrong_link_target".to_owned(), Some("refs".to_owned()))]
    );

    let by_name = FieldValue::Group([("name".to_owned(), text("thing"))].into_iter().collect());
    let ambiguous = Graph::load(vec![
        root(Some(declaring(&[("one", link_field(false, None, None))], &[]))),
        record(0, "Thing"),
        record(0, "A"),
        record(2, "Thing"),
        with_field(record(0, "From"), "one", by_name),
    ]);
    expect_eq!(
        codes(&ambiguous, "From"),
        vec![("ambiguous_link".to_owned(), Some("one".to_owned()))]
    );
}

#[gtest]
fn a_link_into_another_graph_is_not_resolved() {
    let graph_link = FieldValue::Group(
        [
            ("graph".to_owned(), text("studio")),
            ("to".to_owned(), text("Elsewhere")),
        ]
        .into_iter()
        .collect(),
    );
    let graph = Graph::load(vec![
        root(Some(declaring(&[("one", link_field(false, None, None))], &[]))),
        with_field(record(0, "From"), "one", graph_link),
    ]);

    expect_eq!(codes(&graph, "From"), vec![]);
}

#[gtest]
fn an_inverse_is_shown_on_the_target_ordered_by_the_linking_path() {
    let quotes = link_field(true, Some("quoted in"), None);
    let one = |path: &str| FieldValue::Many(vec![text(path)]);
    let graph = Graph::load(vec![
        root(Some(declaring(&[("quotes", quotes)], &[]))),
        record(0, "Passage"),
        with_field(record(0, "Z note"), "quotes", one("Passage")),
        with_field(record(0, "A note"), "quotes", one("Passage")),
    ]);

    let inverses = view(&graph, "Passage").inverses;

    let from: Vec<&str> = inverses["quoted in"]
        .iter()
        .map(|link| link.from.path.as_str())
        .collect();
    expect_eq!(from, vec!["A note", "Z note"]);
    expect_eq!(inverses["quoted in"][0].field.as_str(), "quotes");
}

#[gtest]
fn markdown_links_are_read_relative_to_the_record_then_from_the_root() {
    let graph = Graph::load(vec![
        root(None),
        record(0, "Books"),
        note(
            1,
            "Meyer",
            "[a](Part/One.md) [b](../Other.md) [c](Top.md) [d](Nowhere.md)",
        ),
        note(2, "Part", "x"),
        note(3, "One", "x"),
        note(1, "Other", "[up](../Books/Meyer/Part/One)"),
        note(0, "Top", "x"),
    ]);

    // `Meyer` has children, so its links are read from itself; `..` goes up to `Books`.
    expect_eq!(
        text_links(&graph, "Books/Meyer"),
        vec!["Books/Meyer/Part/One.md", "Books/Other.md", "Top.md", "Nowhere.md"]
    );
    expect_eq!(
        codes(&graph, "Books/Meyer"),
        vec![("broken_link".to_owned(), Some("content".to_owned()))]
    );
    // `Other` has no children, so its links are read from its home, `Books`.
    expect_eq!(text_links(&graph, "Books/Other"), vec!["Books/Meyer/Part/One"]);
    expect_eq!(codes(&graph, "Books/Other"), vec![]);
}

#[gtest]
fn markdown_links_decode_percent_drop_anchors_and_may_name_the_index_file() {
    let graph = Graph::load(vec![
        root(None),
        note(
            0,
            "Meyer",
            "[a](Wiktenauer%20Version/0033.md#top) [b](Meyer/Meyer.md) [c](Meyer.md)",
        ),
        note(1, "Wiktenauer Version", "x"),
        note(2, "0033", "x"),
    ]);

    expect_eq!(
        text_links(&graph, "Meyer"),
        vec!["Meyer/Wiktenauer Version/0033.md", "Meyer/Meyer.md", "Meyer/Meyer.md"]
    );
}

#[gtest]
fn urls_anchors_and_code_are_not_links() {
    let body = "[a](https://example.com) [b](mailto:x@y.z) [c](//host/p) [d](#top)\n\n`[e](Real)` and\n\n```\n[f](Real)\n```\n\n[g](Real)";
    let graph = Graph::load(vec![root(None), note(0, "Doc", body), record(0, "Real")]);

    expect_eq!(text_links(&graph, "Doc"), vec!["Real"]);
    expect_eq!(codes(&graph, "Doc"), vec![]);
}

#[gtest]
fn wikilinks_are_read_only_when_the_settings_name_them() {
    let body = "[[Target]] and [[Dir/Target|words]] and [[Target#part]]";
    let build = |forms: &[&str]| {
        let mut records = vec![root(None)];
        records.extend(settings(forms));
        records.extend([record(0, "Dir"), note(3, "Target", "x"), note(0, "Doc", body)]);
        Graph::load(records)
    };

    let with = build(&["markdown", "wikilink"]);
    let without = build(&["markdown"]);

    expect_eq!(
        text_links(&with, "Doc"),
        vec!["name:Target", "Dir/Target", "name:Target"]
    );
    expect_eq!(text_links(&without, "Doc"), Vec::<String>::new());
    expect_eq!(
        view(&with, ".service/settings").fields["links"],
        json!(["markdown", "wikilink"])
    );
    expect_eq!(codes(&with, ".service/settings"), vec![]);
}

#[gtest]
fn the_settings_links_default_to_markdown() {
    let mut records = vec![root(None), record(0, ".service"), record(1, "settings")];
    records.push(note(0, "Doc", "[a](Real) [[Real]]"));
    records.push(record(0, "Real"));

    let graph = Graph::load(records);

    expect_eq!(text_links(&graph, "Doc"), vec!["Real"]);
    expect_eq!(view(&graph, ".service/settings").defaulted, vec!["links"]);
}

#[gtest]
fn an_email_autolink_is_not_a_link() {
    let graph = Graph::load(vec![
        root(None),
        note(0, "Doc", "<someone@example.com> and [a](Real)"),
        record(0, "Real"),
    ]);

    expect_eq!(text_links(&graph, "Doc"), vec!["Real"]);
    expect_eq!(codes(&graph, "Doc"), vec![]);
}

#[gtest]
fn the_anchor_is_cut_before_percent_decoding() {
    let graph = Graph::load(vec![
        root(None),
        note(0, "Doc", "[a](C%23%20notes.md)"),
        note(0, "C# notes", "x"),
    ]);

    expect_eq!(text_links(&graph, "Doc"), vec!["C# notes.md"]);
    expect_eq!(codes(&graph, "Doc"), vec![]);
}

#[gtest]
fn a_problem_names_the_target_as_plain_text() {
    let graph = Graph::load(vec![root(None), note(0, "Doc", "[a](Gone.md)")]);

    let message = view(&graph, "Doc").problems[0].message.clone();

    expect_eq!(message, "the link to \"Gone.md\" leads nowhere");
}

#[gtest]
fn a_real_settings_record_reads_without_warnings() {
    let group = FieldValue::Group([("jpg".to_owned(), text("image/jpeg"))].into_iter().collect());
    let mut settings = with_field(record(1, "settings"), "ignore", FieldValue::Many(vec![text("*.tmp")]));
    settings = with_field(settings, "commit", FieldValue::Boolean(true));
    settings = with_field(settings, "media", group.clone());
    settings = with_field(settings, "graphs", group);
    let graph = Graph::load(vec![root(None), record(0, ".service"), settings]);

    expect_eq!(codes(&graph, ".service/settings"), vec![]);
    expect_eq!(
        view(&graph, ".service/settings").fields["media"],
        json!({"jpg": "image/jpeg"})
    );
}

fn aliased(mut input: RecordInput, aliases: &[&str]) -> RecordInput {
    input.aliases = Some(aliases.iter().map(|alias| (*alias).to_owned()).collect());
    input
}

fn resolved(graph: &Graph, path: &str) -> Option<String> {
    let idx = graph.resolve(&Ref::parse(path)).ok()?;
    Some(graph.view(idx, true).path)
}

#[gtest]
fn a_path_that_leads_nowhere_is_followed_from_an_alias() {
    let graph = Graph::load(vec![
        root(None),
        aliased(record(0, "C"), &["A/B"]),
        record(1, "x"),
        note(1, "Doc", ""),
    ]);

    expect_eq!(resolved(&graph, "A/B"), Some("C".to_owned()));
    expect_eq!(resolved(&graph, "a/b/X"), Some("C/x".to_owned()));
    expect_eq!(resolved(&graph, "A/B/Doc.md"), Some("C/Doc".to_owned()));
    expect_eq!(resolved(&graph, "A/B/missing"), None);
    expect_eq!(resolved(&graph, "A"), None);
}

#[gtest]
fn an_alias_matches_with_the_extension_of_the_record() {
    let graph = Graph::load(vec![root(None), aliased(note(0, "Moved", ""), &["Old/Note"])]);

    expect_eq!(resolved(&graph, "Old/Note.md"), Some("Moved".to_owned()));
    expect_eq!(resolved(&graph, "Old/Note.pdf"), None);
}

#[gtest]
fn a_direct_hit_wins_over_an_alias() {
    let graph = Graph::load(vec![
        root(None),
        record(0, "A"),
        record(1, "B"),
        aliased(record(0, "C"), &["A/B"]),
    ]);

    expect_eq!(resolved(&graph, "A/B"), Some("A/B".to_owned()));
}

#[gtest]
fn several_records_with_one_alias_are_ambiguous() {
    let graph = Graph::load(vec![
        root(None),
        aliased(record(0, "C"), &["Old"]),
        aliased(record(0, "D"), &["old"]),
    ]);

    expect_eq!(
        graph.resolve(&Ref::parse("Old/x")),
        Err(typed_graph_core::Refusal::Ambiguous {
            reference: "Old/x".to_owned(),
            count: 2
        })
    );
}

#[gtest]
fn text_links_read_in_order_relative_root_then_each_through_an_alias() {
    let graph = Graph::load(vec![
        root(None),
        record(0, "Dir"),
        aliased(record(0, "New"), &["Old"]),
        record(2, "x"),
        aliased(record(0, "Moved"), &["Dir/Gone"]),
        note(1, "Doc", "[a](Gone) [b](Old/x) [c](/Old/x) [d](../Old/x)"),
    ]);

    expect_eq!(codes(&graph, "Dir/Doc"), vec![]);
    expect_eq!(
        text_links(&graph, "Dir/Doc"),
        vec!["Dir/Gone", "Old/x", "Old/x", "Old/x"]
    );
}

fn view_path(graph: &Graph, idx: usize) -> String {
    graph.view(idx, true).path
}

#[gtest]
fn a_record_moved_twice_is_found_by_its_first_path() {
    let graph = Graph::load(vec![
        root(None),
        aliased(record(0, "B"), &["A"]),
        record(0, "C"),
        aliased(record(2, "x"), &["B/x"]),
    ]);

    let found = graph.resolve(&Ref::parse("A/x"));

    let found = found.map(|idx| view_path(&graph, idx));
    expect_that!(found, ok(eq("C/x")));
}

#[gtest]
fn a_path_through_aliases_that_loops_ends() {
    let graph = Graph::load(vec![root(None), aliased(record(0, "P"), &["P/q"])]);

    expect_that!(graph.resolve(&Ref::parse("P/q/n")), err(anything()));
}

#[gtest]
fn a_path_through_a_record_below_its_own_old_path_ends() {
    // `P` was moved below a new `P`.
    let graph = Graph::load(vec![root(None), record(0, "P"), aliased(record(1, "2025"), &["P"])]);

    expect_that!(graph.resolve(&Ref::parse("P/nope")), err(anything()));
}
