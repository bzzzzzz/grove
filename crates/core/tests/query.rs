//! The query language, through `Graph::query`: how it is read, and what it matches.

use googletest::prelude::*;
use indexmap::IndexMap;
use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use serde_json::json;
use typed_graph_core::{
    BlobInfo, Content, Declarations, FieldDecl, FieldKind, FieldValue, Graph, Number, Origin, QueryOptions,
    RecordInput, Refusal, TypeDecl, Writer,
};

/// 2026-01-31 12:00 in a zone two hours ahead of UTC.
fn now() -> ZonedDateTime {
    let instant: Timestamp = "2026-01-31T10:00:00Z".parse().expect("a timestamp");
    instant.to_zoned_datetime(TimeZone::fixed(Offset::constant(2)))
}

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn blob(home: usize, name: &str, extension: &str, media_type: &str, text: Option<&str>) -> RecordInput {
    RecordInput {
        blob: Some(BlobInfo {
            media_type: media_type.into(),
            extension: extension.into(),
            size: 0,
            hash: String::new(),
        }),
        text: text.map(str::to_owned),
        ..record(home, name)
    }
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn many(values: Vec<FieldValue>) -> FieldValue {
    FieldValue::Many(values)
}

fn group(entries: Vec<(&str, FieldValue)>) -> FieldValue {
    FieldValue::Group(entries.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn int(value: i64) -> FieldValue {
    FieldValue::Number(Number::Integer(value))
}

fn with(mut input: RecordInput, name: &str, value: FieldValue) -> RecordInput {
    input.fields.insert(name.to_owned(), value);
    input
}

fn typed(mut input: RecordInput, type_name: &str) -> RecordInput {
    input.r#type = Some(type_name.to_owned());
    input
}

fn field(kind: FieldKind) -> FieldDecl {
    FieldDecl::of_kind(kind)
}

fn declarations() -> Declarations {
    let fields: IndexMap<String, FieldDecl> = IndexMap::from([
        ("label".to_owned(), field(FieldKind::Text)),
        (
            "kind".to_owned(),
            FieldDecl {
                choices: Some(vec!["a".into(), "b".into()]),
                ..field(FieldKind::Choice)
            },
        ),
        ("count".to_owned(), field(FieldKind::Number)),
        ("done".to_owned(), field(FieldKind::Boolean)),
        ("due".to_owned(), field(FieldKind::Date)),
        ("at".to_owned(), field(FieldKind::Datetime)),
        ("site".to_owned(), field(FieldKind::Url)),
        ("owner".to_owned(), field(FieldKind::Link)),
        (
            "quotes".to_owned(),
            FieldDecl {
                many: true,
                inverse: Some("quoted in".into()),
                ..field(FieldKind::Link)
            },
        ),
        (
            "tags".to_owned(),
            FieldDecl {
                many: true,
                ..field(FieldKind::Text)
            },
        ),
        (
            "address".to_owned(),
            FieldDecl {
                fields: IndexMap::from([
                    ("city".to_owned(), field(FieldKind::Text)),
                    ("zip".to_owned(), field(FieldKind::Number)),
                ]),
                ..field(FieldKind::Group)
            },
        ),
        (
            "status".to_owned(),
            FieldDecl {
                default: Some(text("open")),
                ..field(FieldKind::Text)
            },
        ),
    ]);
    let task = TypeDecl {
        content: Some(Content::None),
        fields: IndexMap::from([("req".to_owned(), field(FieldKind::Text))]),
        complete: vec!["req".into()],
        ..Default::default()
    };
    Declarations {
        fields,
        types: IndexMap::from([("task".to_owned(), task)]),
        ..Default::default()
    }
}

fn root() -> RecordInput {
    RecordInput {
        name: "root".into(),
        declares: Some(declarations()),
        ..Default::default()
    }
}

/// The records of the tests, by index: 1 A, 2 B, 3 C, 4 A/Kid, 5 S, 6 Notes, 7 Notes/N1, 8 Notes/N2, 9 Notes/T,
/// 10 .service, 11 .service/x, 12 P, 13 P/Q, 14 Ord, 15-18 Ord/O1..O4, 19 T1, 20 T2, 21 Dup1, 22 dup1, 23 D, 24 Z.
fn world() -> Graph {
    let a = with(record(0, "A"), "label", text("Alpha"));
    let a = with(a, "kind", text("a"));
    let a = with(a, "count", int(3));
    let a = with(a, "done", FieldValue::Boolean(true));
    let a = with(a, "due", FieldValue::Date("2026-02-01".into()));
    let a = with(a, "at", FieldValue::Datetime("2026-02-01T10:00:00Z".into()));
    let a = with(a, "site", text("https://x.org/Foo"));
    let a = with(a, "owner", text("B"));
    let a = with(a, "tags", many(vec![text("x"), text("y")]));
    let a = with(a, "address", group(vec![("city", text("Paris")), ("zip", int(75))]));
    let a = with(a, "memo", text("hi there"));
    let a = RecordInput {
        id: Some("a-id".into()),
        title: Some("The Alpha".into()),
        aliases: Some(vec!["Old/A".into()]),
        related: Some(vec![text("B"), text("Nowhere")]),
        sources: Some(vec![group(vec![("at", text("u")), ("kind", text("repo"))])]),
        ..a
    };
    let b = with(record(0, "B"), "label", text("Beta"));
    let b = with(b, "count", int(10));
    let b = with(b, "due", FieldValue::Date("2026-01-15".into()));
    let b = with(b, "status", text("closed"));
    let b = with(b, "owner", text("C"));
    let b = with(b, "quotes", many(vec![text("A")]));
    let c = with(record(0, "C"), "label", text("gamma"));
    let c = with(c, "kind", text("zzz"));
    let c = with(c, "count", text("ten"));
    let c = with(c, "weight", FieldValue::Number(Number::Float(2.5)));
    let c = with(c, "when", FieldValue::Date("2026-01-01".into()));
    let c = with(c, "lunch", FieldValue::Time("12:00:00".into()));
    let c = with(c, "address", group(vec![("city", int(5)), ("zip", int(3))]));
    let s = RecordInput {
        parent: Some(vec![text("A")]),
        ..record(0, "S")
    };
    let p = RecordInput {
        parent: Some(vec![text("P/Q")]),
        ..record(0, "P")
    };
    let view = RecordInput {
        view: Some(json!({"query": "where x", "limit": 5})),
        ..record(0, "V")
    };
    Graph::load(vec![
        root(),
        a,
        b,
        c,
        record(1, "Kid"),
        s,
        record(0, "Notes"),
        blob(
            6,
            "N1",
            "md",
            "text/markdown",
            Some("The Quick brown fox, see [b](../B)"),
        ),
        blob(6, "N2", "md", "text/markdown", Some("a slow turtle")),
        blob(6, "T", "txt", "text/plain", Some("quick check")),
        record(0, ".service"),
        record(10, "x"),
        p,
        record(12, "Q"),
        record(0, "Ord"),
        with(with(record(14, "O1"), "count", int(2)), "tags", many(vec![text("a")])),
        with(record(14, "O2"), "count", int(1)),
        record(14, "O3"),
        with(record(14, "O4"), "count", int(1)),
        typed(record(0, "T1"), "task"),
        with(typed(record(0, "T2"), "task"), "req", text("set")),
        record(0, "Dup1"),
        record(0, "dup1"),
        with(record(0, "D"), "owner", text("Nowhere")),
        with(record(0, "Z"), "due", FieldValue::Date("2026-02-28".into())),
        view,
    ])
}

fn options() -> QueryOptions {
    QueryOptions {
        scope: None,
        service: false,
        now: now(),
    }
}

fn run_with(graph: &Graph, query: &str, options: &QueryOptions) -> Vec<String> {
    let found = graph.query(query, options).expect("the query is accepted");
    found.iter().map(|&idx| graph.view(idx, true).path).collect()
}

fn run(graph: &Graph, query: &str) -> Vec<String> {
    run_with(graph, query, &options())
}

fn refusal(graph: &Graph, query: &str) -> Refusal {
    graph.query(query, &options()).expect_err("the query is refused")
}

fn paths(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[gtest]
fn an_empty_query_answers_every_record_but_the_service_tree_in_path_order() {
    let graph = world();

    let all = run(&graph, "");

    expect_eq!(all.len(), 24);
    expect_eq!(all[0], "");
    expect_that!(all, not(contains(eq(".service"))));
    expect_eq!(all[1], "A");
    expect_eq!(all[2], "A/Kid");
}

#[gtest]
fn and_binds_tighter_than_or_and_not_tighter_than_and() {
    let graph = world();

    expect_eq!(run(&graph, "where name = A or name = B and name = C"), paths(&["A"]));
    expect_eq!(run(&graph, "where (name = A or name = B) and name = B"), paths(&["B"]));
    expect_eq!(
        run(&graph, "where not name = A and name = Kid or name = B"),
        paths(&["A/Kid", "B"])
    );
    expect_eq!(run(&graph, "where not (name = A or name != A)"), paths(&[]));
}

#[gtest]
fn quoted_strings_take_two_escapes_and_any_other_backslash_is_itself() {
    let graph = world();
    let tricky = vec![
        with(record(0, "Q1"), "label", text("say \"hi\"")),
        with(record(0, "Q2"), "label", text("back\\slash")),
        with(record(0, "Q3"), "label", text("a\\nb")),
    ];
    let mut records = vec![root()];
    records.extend(tricky);
    let graph_with_quotes = Graph::load(records);

    expect_eq!(run(&graph_with_quotes, r#"where label = "say \"hi\"""#), paths(&["Q1"]));
    expect_eq!(
        run(&graph_with_quotes, r#"where label = "back\\slash""#),
        paths(&["Q2"])
    );
    expect_eq!(run(&graph_with_quotes, r#"where label = "a\nb""#), paths(&["Q3"]));
    expect_eq!(run(&graph, r#"where label = "Alpha""#), paths(&["A"]));
}

#[gtest]
fn a_field_may_be_quoted_or_in_backticks_and_is_compared_by_key() {
    let graph = world();

    expect_eq!(run(&graph, "where `label` = Alpha"), paths(&["A"]));
    expect_eq!(run(&graph, "where `address`.`city` = Paris"), paths(&["A"]));
    expect_eq!(run(&graph, "where address.CITY = Paris"), paths(&["A"]));
    let ordered = Graph::load(vec![root(), with(record(0, "R"), "order", text("x"))]);
    expect_eq!(run(&ordered, "where `order` = x"), paths(&["R"]));
}

#[gtest]
fn missing_and_problem_take_a_name_only_when_a_name_follows() {
    let graph = world();
    let queries = [
        ("where type = task and missing", vec!["T1"]),
        ("where missing and type = task", vec!["T1"]),
        ("where (missing) and type = task", vec!["T1"]),
        ("where type = task and missing order by path", vec!["T1"]),
        ("where type = task and missing req", vec!["T1"]),
        ("where missing req and type = task", vec!["T1"]),
        ("where (missing req) and type = task", vec!["T1"]),
        ("where type = task and (missing req)", vec!["T1"]),
        ("where type = task and missing req order by path", vec!["T1"]),
        ("where problem broken_link and name = A", vec!["A"]),
        ("where problem and name = A", vec!["A"]),
        ("where (problem) and name = A", vec!["A"]),
        ("where name = A and problem order by path", vec!["A"]),
        ("where name = A and problem", vec!["A"]),
        ("where name = A and (problem warning)", vec!["A"]),
    ];
    for (query, expected) in queries {
        expect_eq!(run(&graph, query), paths(&expected), "{query}");
    }
}

#[gtest]
fn problems_are_told_by_level_and_by_code() {
    let graph = world();

    expect_eq!(run(&graph, "where problem error"), paths(&["Dup1", "dup1"]));
    expect_eq!(run(&graph, "where problem duplicate_key"), paths(&["Dup1", "dup1"]));
    expect_eq!(run(&graph, "where problem broken_link"), paths(&["A", "D"]));
    expect_eq!(run(&graph, "where problem warning and name = A"), paths(&["A"]));
    expect_eq!(run(&graph, "where problem BROKEN_LINK"), paths(&[]));
}

#[gtest]
fn offsets_are_written_together_or_apart_and_a_quoted_today_is_text() {
    let graph = world();

    for written in ["today+1d", "today + 1d", "today +1d", "now+1d", "now + 1d"] {
        expect_eq!(
            run(&graph, &format!("where due = {written}")),
            paths(&["A"]),
            "{written}"
        );
    }
    expect_eq!(run(&graph, "where due = today - 16d"), paths(&["B"]));
    expect_eq!(run(&graph, "where due = today-16d"), paths(&["B"]));
    expect_eq!(run(&graph, "where due = today+1w"), paths(&[]));
    expect_eq!(run(&graph, "where due = today+1y"), paths(&[]));
    expect_eq!(run(&graph, r#"where due = "today""#), paths(&[]));
    expect_eq!(run(&graph, r#"where label = "today""#), paths(&[]));
}

#[gtest]
fn a_month_added_at_a_months_end_lands_on_the_last_day_of_the_next() {
    let graph = world();

    expect_eq!(run(&graph, "where due = today + 1mo"), paths(&["Z"]));
    expect_eq!(run(&graph, "where due > today and due < today + 1mo"), paths(&["A"]));
}

#[gtest]
fn a_bad_offset_is_refused_with_its_position() {
    let graph = world();

    for (query, at) in [
        ("where due = today + 1x", 13),
        ("where due = today + d", 13),
        ("where due = today + 99999999999999d", 13),
        ("where due = today+1", 13),
        ("where due = today +", 13),
    ] {
        let refused = refusal(&graph, query);
        expect_that!(
            refused,
            matches_pattern!(Refusal::InvalidQuery {
                message: starts_with(format!("at character {at}: "))
            }),
            "{query}"
        );
    }
}

#[gtest]
fn errors_say_where_they_are_in_characters_and_what_was_expected() {
    let graph = world();
    let cases = [
        (r#"where label = "abc"#, "at character 15: this quote is never closed"),
        (
            "where (name = A",
            "at character 16: expected `)`, found the end of the query",
        ),
        (
            "where name A",
            "at character 12: expected an operator, `is set` or `->` after the field, found `A`",
        ),
        (
            "where order = 1",
            "at character 7: expected a field, found the keyword `order`",
        ),
        (
            "where name = A foo",
            "at character 16: expected the end of the query, found `foo`",
        ),
        (
            "where name =",
            "at character 13: expected a value, found the end of the query",
        ),
        ("where owner -> name = A", "at character 16: expected `(`, found `name`"),
        (
            "name = A",
            "at character 1: expected the end of the query, found `name`",
        ),
        ("where é = 1 and )", "at character 17: expected a field, found `)`"),
        (
            "limit x",
            "at character 7: expected a whole number after `limit`, found \"x\"",
        ),
        ("order path", "at character 7: expected `by`, found `path`"),
    ];
    for (query, message) in cases {
        expect_eq!(
            graph.query(query, &options()).err(),
            Some(Refusal::InvalidQuery {
                message: message.to_owned()
            }),
            "{query}"
        );
    }
}

#[gtest]
fn a_from_or_under_that_leads_nowhere_or_to_several_records_is_invalid() {
    let graph = world();

    for query in [
        "from Nowhere",
        "where under Nowhere",
        "from A, Nowhere",
        "from id:nope",
        "from other:A",
    ] {
        expect_that!(
            graph.query(query, &options()),
            err(matches_pattern!(Refusal::InvalidQuery { .. })),
            "{query}"
        );
    }
    expect_that!(
        graph.query("from DUP1", &options()),
        err(matches_pattern!(Refusal::InvalidQuery {
            message: contains_substring("leads to 2 records")
        }))
    );
}

#[gtest]
fn a_trait_test_is_unsupported_as_traits_are_not_read_yet() {
    let graph = world();

    expect_that!(
        graph.query("where is upheap.workable", &options()),
        err(matches_pattern!(Refusal::Unsupported { .. }))
    );
}

#[gtest]
fn replaces_and_what_replaces_a_record_are_read() {
    let old = record(0, "Old");
    let new = RecordInput {
        replaces: Some(vec![text("Old")]),
        ..record(0, "New")
    };
    let graph = Graph::load(vec![root(), old, new]);

    expect_eq!(run(&graph, "where replaces = Old"), paths(&["New"]));
    expect_eq!(run(&graph, "where replaces -> (name = Old)"), paths(&["New"]));
    expect_eq!(run(&graph, "where replaced_by is set"), paths(&["Old"]));
    expect_eq!(run(&graph, "where replaced_by = New"), paths(&["Old"]));
    expect_eq!(
        run(&graph, "where not \"replaced by\" is set and name ~ \"e\""),
        paths(&["New"])
    );
}

#[gtest]
fn origin_is_read_by_who_wrote_and_by_what_is_unconfirmed() {
    let by_agent = RecordInput {
        origin: Some(Origin {
            by: Some(Writer::Agent),
            unconfirmed: ["owned by".to_owned(), "signed".to_owned()].into_iter().collect(),
        }),
        ..record(0, "Drafted")
    };
    let by_person = RecordInput {
        origin: Some(Origin {
            by: Some(Writer::Person),
            ..Default::default()
        }),
        ..record(0, "Written")
    };
    let graph = Graph::load(vec![root(), by_agent, by_person, record(0, "Unknown")]);

    expect_eq!(run(&graph, "where origin.by = agent"), paths(&["Drafted"]));
    expect_eq!(run(&graph, "where origin.unconfirmed = signed"), paths(&["Drafted"]));
    expect_eq!(run(&graph, "where origin.unconfirmed = owned_by"), paths(&["Drafted"]));
    expect_eq!(run(&graph, "where origin.unconfirmed is set"), paths(&["Drafted"]));
    expect_eq!(
        run(&graph, "where origin is set order by path"),
        paths(&["Drafted", "Written"])
    );
    expect_eq!(
        run(&graph, "where not origin.by = agent and name ~ \"n\""),
        paths(&["Unknown", "Written"])
    );
}

#[gtest]
fn each_kind_compares_as_the_table_says() {
    let graph = world();
    let table = [
        // text, choice and url: exact, by code point, containing ignoring case
        ("label = Alpha", vec!["A"]),
        ("label = alpha", vec![]),
        ("label < Beta", vec!["A"]),
        ("label >= gamma", vec!["C"]),
        ("label ~ \"LPH\"", vec!["A"]),
        ("kind = a", vec!["A"]),
        ("kind = zzz", vec![]),
        ("site ~ \"X.ORG\"", vec!["A"]),
        ("site = \"https://x.org/Foo\"", vec!["A"]),
        // a number
        ("count = 3", vec!["A"]),
        ("count >= 3", vec!["A", "B"]),
        ("count < 3 and count > 2", vec![]),
        ("count = 3.0", vec!["A"]),
        ("count = abc", vec![]),
        ("count != 3 and name = B", vec!["B"]),
        ("count ~ 3", vec![]),
        // a boolean
        ("done = true", vec!["A"]),
        ("done = false", vec![]),
        ("done = yes", vec![]),
        ("done != false", vec!["A"]),
        ("done < true", vec![]),
        ("done ~ true", vec![]),
        // a date
        ("due = 2026-02-01", vec!["A"]),
        ("due < 2026-02-01", vec!["B"]),
        ("due = 2026-13-01", vec![]),
        ("due = \"2026-02-01\"", vec!["A"]),
        ("due = 2026-02-01T00:00:00Z", vec![]),
        ("due ~ 2026", vec![]),
        ("due = today + 1d", vec!["A"]),
        // a datetime: a date is the start of that day in the caller's zone
        ("at = 2026-02-01T10:00:00Z", vec!["A"]),
        ("at = 2026-02-01T12:00:00+02:00", vec!["A"]),
        ("at > now", vec!["A"]),
        ("at > today", vec!["A"]),
        ("at >= 2026-02-01", vec!["A"]),
        ("at < 2026-02-01", vec![]),
        ("at < 2026-02-01T00:00:00+14:00", vec![]),
        ("at = 2026-02-01T10:00:00", vec![]),
        ("at ~ 2026", vec![]),
        // a name, by key
        ("name = alpha", vec![]),
        ("name = a", vec!["A"]),
        ("type = TASK and name != t1", vec!["T2"]),
        ("name ~ \"IDE\"", vec![]),
        ("name < B and name > A", vec![]),
        ("name ~ \"kid\"", vec!["A/Kid"]),
        // a path, by key segment by segment
        ("path = a/kid", vec!["A/Kid"]),
        ("path = a_kid", vec![]),
        ("path = \"/A/Kid/\"", vec!["A/Kid"]),
        ("path ~ \"KID\"", vec!["A/Kid"]),
        ("path < A and path ~ \"\"", vec![""]),
        // a link, by the record it leads to
        ("owner = B", vec!["A"]),
        ("owner = id:a-id", vec![]),
        ("owner != B", vec!["B"]),
        ("owner = Nowhere", vec![]),
        ("owner != Nowhere", vec![]),
        ("owner < B", vec![]),
        ("owner ~ B", vec![]),
        ("owner is set and name = D", vec!["D"]),
        ("quoted_in = B", vec!["A"]),
        // kinds that compare with nothing
        ("lunch is set", vec!["C"]),
        ("lunch = 12:00:00", vec![]),
        ("lunch != 12:00:00", vec![]),
        ("address = x", vec![]),
        ("address != x", vec![]),
        ("address is set", vec!["A", "C"]),
        ("sources.at = u", vec!["A"]),
        ("sources = u", vec![]),
        ("content = x", vec![]),
    ];
    for (condition, expected) in table {
        let found = run(&graph, &format!("where {condition}"));
        let found: Vec<String> = found.into_iter().filter(|path| !path.starts_with("Ord")).collect();
        expect_eq!(found, paths(&expected), "{condition}");
    }
}

#[gtest]
fn not_equal_needs_a_value() {
    let graph = world();

    expect_eq!(run(&graph, "where req != x and type = task"), paths(&["T2"]));
    expect_eq!(run(&graph, "where count != 3 and name = A"), paths(&[]));
    expect_eq!(run(&graph, "where count != 3 and name = C"), paths(&[]));
}

#[gtest]
fn an_invalid_value_is_missing_and_a_declared_field_reads_its_default() {
    let graph = world();

    expect_eq!(run(&graph, "where count is set and name = C"), paths(&[]));
    expect_eq!(run(&graph, "where missing count and name = C"), paths(&["C"]));
    expect_eq!(run(&graph, "where missing kind and name = C"), paths(&["C"]));
    expect_eq!(run(&graph, "where status = open and name = A"), paths(&["A"]));
    expect_eq!(run(&graph, "where status = closed"), paths(&["B"]));
    expect_eq!(run(&graph, "where missing status and name = A"), paths(&[]));
}

#[gtest]
fn an_undeclared_field_counts_in_the_kind_it_was_read_as() {
    let graph = world();

    expect_eq!(run(&graph, "where weight > 2"), paths(&["C"]));
    expect_eq!(run(&graph, "where weight = 2.5"), paths(&["C"]));
    expect_eq!(run(&graph, "where when = 2026-01-01"), paths(&["C"]));
    expect_eq!(run(&graph, "where when < today"), paths(&["C"]));
    expect_eq!(run(&graph, "where memo ~ THERE"), paths(&["A"]));
}

#[gtest]
fn groups_are_read_into_by_key_and_an_invalid_entry_is_missing() {
    let graph = world();

    expect_eq!(run(&graph, "where address.city = Paris"), paths(&["A"]));
    expect_eq!(run(&graph, "where address.zip > 50"), paths(&["A"]));
    expect_eq!(run(&graph, "where address.zip = 3"), paths(&["C"]));
    expect_eq!(run(&graph, "where address.city is set"), paths(&["A"]));
    expect_eq!(run(&graph, "where address.nothing is set"), paths(&[]));
    expect_eq!(run(&graph, "where address.city.deeper is set"), paths(&[]));
}

#[gtest]
fn a_many_field_holds_when_any_item_matches() {
    let graph = world();

    expect_eq!(run(&graph, "where tags = x"), paths(&["A"]));
    expect_eq!(run(&graph, "where tags = z"), paths(&[]));
    expect_eq!(run(&graph, "where tags != x and name = A"), paths(&["A"]));
    expect_eq!(run(&graph, "where tags = x and tags = y"), paths(&["A"]));
    expect_eq!(
        run(&graph, "where tags = x and tags = y and tags != x and tags != y"),
        paths(&["A"])
    );
}

#[gtest]
fn the_built_in_parts_are_fields() {
    let graph = world();
    let table = [
        ("name = B", vec!["B"]),
        ("title ~ \"the alp\"", vec!["A"]),
        ("title = B", vec!["B"]),
        ("id = a-id", vec!["A"]),
        ("id is set", vec!["A"]),
        ("aliases = old/a", vec!["A"]),
        ("media = text/markdown", vec!["Notes/N1", "Notes/N2"]),
        ("extension = txt", vec!["Notes/T"]),
        ("extension is set", vec!["Notes/N1", "Notes/N2", "Notes/T"]),
        ("parent = A", vec!["A/Kid", "S"]),
        ("parent = P/Q", vec!["P"]),
        ("children -> (name = Kid)", vec!["A"]),
        ("children = Notes/N1", vec!["Notes"]),
        ("related = B", vec!["A", "Notes/N1"]),
        ("related -> (name = B)", vec!["A", "Notes/N1"]),
        ("related = Nowhere", vec![]),
        ("sources.kind = repo", vec!["A"]),
        ("content is set", vec!["Notes/N1", "Notes/N2", "Notes/T"]),
        ("declares is set", vec![""]),
        ("declares.fields.label.kind = text", vec![""]),
        ("declares.types.task is set", vec![""]),
        ("view.query = \"where x\"", vec!["V"]),
        ("view.limit = 5", vec!["V"]),
        ("trait is set", vec![]),
    ];
    for (condition, expected) in table {
        expect_eq!(
            run(&graph, &format!("where {condition}")),
            paths(&expected),
            "{condition}"
        );
    }
}

#[gtest]
fn an_empty_declares_is_not_set_and_children_follow_the_service_option() {
    let empty_root = RecordInput {
        name: "root".into(),
        declares: Some(Declarations::default()),
        ..Default::default()
    };
    let graph = Graph::load(vec![empty_root, record(0, ".service")]);
    let with_service = QueryOptions {
        service: true,
        ..options()
    };

    expect_eq!(run(&graph, "where declares is set"), paths(&[]));
    expect_eq!(run(&graph, "where children is set"), paths(&[]));
    expect_eq!(run_with(&graph, "where children is set", &with_service), paths(&[""]));
}

#[gtest]
fn a_link_is_followed_to_the_records_it_leads_to_and_nested() {
    let graph = world();

    expect_eq!(run(&graph, "where owner -> (name = B)"), paths(&["A"]));
    expect_eq!(run(&graph, "where owner -> (owner -> (name = C))"), paths(&["A"]));
    expect_eq!(run(&graph, "where owner -> (name = C)"), paths(&["B"]));
    expect_eq!(run(&graph, "where owner -> (name = X or label = Beta)"), paths(&["A"]));
    expect_eq!(run(&graph, "where owner -> (not name = B)"), paths(&["B"]));
    expect_eq!(
        run(&graph, "where owner -> (name = B) and owner -> (name = C)"),
        paths(&[])
    );
    expect_eq!(run(&graph, "where quoted_in -> (label = Beta)"), paths(&["A"]));
    expect_eq!(run(&graph, "where quoted_in is set"), paths(&["A"]));
}

#[gtest]
fn under_goes_through_secondary_parents_and_ends_on_a_cycle() {
    let graph = world();

    expect_eq!(run(&graph, "where under A"), paths(&["A/Kid", "S"]));
    expect_eq!(run(&graph, "where under P"), paths(&["P/Q"]));
    expect_eq!(run(&graph, "where under P/Q"), paths(&["P"]));
    expect_eq!(run(&graph, "from P"), paths(&["P/Q"]));
    expect_eq!(run(&graph, "where under \"\" and name = A"), paths(&["A"]));
    expect_eq!(run(&graph, "where under id:a-id and name = S"), paths(&["S"]));
}

#[gtest]
fn from_takes_several_refs_and_the_service_tree_only_when_asked() {
    let graph = world();
    let with_service = QueryOptions {
        service: true,
        ..options()
    };

    expect_eq!(
        run(&graph, "from A, Notes"),
        paths(&["A/Kid", "Notes/N1", "Notes/N2", "Notes/T", "S"])
    );
    expect_eq!(run(&graph, "from A, A order by path desc"), paths(&["S", "A/Kid"]));
    expect_eq!(run(&graph, "from \"\", A where name = Kid"), paths(&["A/Kid"]));
    expect_eq!(run(&graph, "where name = x"), paths(&[]));
    expect_eq!(
        run_with(&graph, "where name = x", &with_service),
        paths(&[".service/x"])
    );
    expect_eq!(run(&graph, "from .service"), paths(&[".service/x"]));
    expect_eq!(run(&graph, "from .service/x"), paths(&[]));
    expect_eq!(run(&graph, "from A, .service where name = x"), paths(&[".service/x"]));
    expect_eq!(run(&graph, "where name = .service"), paths(&[]));
}

#[gtest]
fn a_scope_and_a_from_both_hold() {
    let graph = world();
    let scope = |path: &str| QueryOptions {
        scope: Some(
            graph
                .resolve(&typed_graph_core::Ref::parse(path))
                .expect("the record exists"),
        ),
        ..options()
    };

    expect_eq!(run_with(&graph, "", &scope("A")), paths(&["A/Kid", "S"]));
    expect_eq!(run_with(&graph, "from Notes", &scope("A")), paths(&[]));
    expect_eq!(run_with(&graph, "from \"\" where name = S", &scope("A")), paths(&["S"]));
    expect_eq!(run_with(&graph, "", &scope(".service")), paths(&[".service/x"]));
}

#[gtest]
fn order_is_by_the_fields_named_then_path_with_missing_values_last_either_way() {
    let graph = world();

    expect_eq!(
        run(&graph, "from Ord order by count"),
        paths(&["Ord/O2", "Ord/O4", "Ord/O1", "Ord/O3"])
    );
    expect_eq!(
        run(&graph, "from Ord order by count desc"),
        paths(&["Ord/O1", "Ord/O2", "Ord/O4", "Ord/O3"])
    );
    expect_eq!(
        run(&graph, "from Ord order by count asc, name desc"),
        paths(&["Ord/O4", "Ord/O2", "Ord/O1", "Ord/O3"])
    );
    expect_eq!(
        run(&graph, "from Ord order by name desc"),
        paths(&["Ord/O4", "Ord/O3", "Ord/O2", "Ord/O1"])
    );
}

#[gtest]
fn only_what_orders_orders() {
    let graph = world();

    // A many field counts as having no value, even with one item; so do links and booleans.
    expect_eq!(
        run(&graph, "from Ord order by tags"),
        paths(&["Ord/O1", "Ord/O2", "Ord/O3", "Ord/O4"])
    );
    expect_eq!(
        run(&graph, "from Ord order by tags desc"),
        paths(&["Ord/O1", "Ord/O2", "Ord/O3", "Ord/O4"])
    );
    expect_eq!(
        run(&graph, "where name = A or name = B or name = C order by done desc, due"),
        paths(&["B", "A", "C"])
    );
    expect_eq!(
        run(&graph, "where name = A or name = B or name = C order by due desc"),
        paths(&["A", "B", "C"])
    );
    expect_eq!(
        run(&graph, "where name = A or name = B or name = C order by title desc"),
        paths(&["A", "C", "B"])
    );
    expect_eq!(
        run(&graph, "where name = A or name = B or name = C order by at desc, label"),
        paths(&["A", "B", "C"])
    );
    expect_eq!(
        run(
            &graph,
            "where name = A or name = B or name = C order by aliases, label desc"
        ),
        paths(&["C", "B", "A"])
    );
}

#[gtest]
fn limit_cuts_after_ordering_and_zero_is_allowed() {
    let graph = world();

    expect_eq!(
        run(&graph, "from Ord order by count limit 2"),
        paths(&["Ord/O2", "Ord/O4"])
    );
    expect_eq!(run(&graph, "from Ord limit 0"), paths(&[]));
    expect_eq!(run(&graph, "from Ord limit 99").len(), 4);
}

#[gtest]
fn text_holds_whole_words_ignoring_case() {
    let graph = world();

    expect_eq!(run(&graph, "where text \"QUICK\""), paths(&["Notes/N1", "Notes/T"]));
    expect_eq!(run(&graph, "where text \"quic\""), paths(&[]));
    expect_eq!(run(&graph, "where text \"quick, FOX!\""), paths(&["Notes/N1"]));
    expect_eq!(run(&graph, "where text \"quick turtle\""), paths(&[]));
    expect_eq!(run(&graph, "where text \"!!\""), paths(&[]));
    expect_eq!(
        run(&graph, "where not text \"quick\" and type = task"),
        paths(&["T1", "T2"])
    );
}

#[gtest]
fn a_bare_now_or_today_is_text_where_no_time_is_held() {
    let graph = Graph::load(vec![
        root(),
        with(record(0, "Today"), "when", text("now")),
        with(record(0, "B"), "when", text("now-playing")),
    ]);

    expect_eq!(run(&graph, "where name = today"), paths(&["Today"]));
    expect_eq!(run(&graph, "where when = now"), paths(&["Today"]));
    expect_eq!(run(&graph, "where when = now-playing"), paths(&["B"]));
    expect_eq!(run(&graph, "where when = now+1d"), paths(&[]));
}

#[gtest]
fn children_include_the_secondary_ones() {
    let mut kid = record(1, "Kid");
    kid.parent = Some(vec![text("B")]);
    let graph = Graph::load(vec![root(), record(0, "A"), record(0, "B"), kid]);

    expect_eq!(run(&graph, "where children -> (name = Kid)"), paths(&["A", "B"]));
}

#[gtest]
fn an_inverse_leads_to_its_holder_when_a_sibling_has_the_same_name() {
    let quotes = many(vec![text("T")]);
    let graph = Graph::load(vec![
        root(),
        record(0, "T"),
        with(blob(0, "Scan", "md", "text/markdown", None), "quotes", quotes),
        blob(0, "Scan", "txt", "text/plain", None),
    ]);

    expect_eq!(run(&graph, "where quoted_in -> (title = Scan)"), paths(&["T"]));
}
