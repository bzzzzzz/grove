//! Types, fields and values read against declarations, through the public API.

use googletest::prelude::*;
use indexmap::IndexMap;
use serde_json::{Value, json};
use typed_graph_core::{
    BlobInfo, BlobTypes, ByShape, ChildTypes, Content, Declarations, FieldDecl, FieldKind, FieldValue, Graph,
    MatchRule, Number, QueryOptions, RecordInput, Ref, Rules, SearchOptions, SourceKind, TypeDecl,
};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn blob(home: usize, name: &str, extension: &str, media_type: &str) -> RecordInput {
    let blob = BlobInfo {
        media_type: media_type.into(),
        extension: extension.into(),
        size: 0,
        hash: String::new(),
    };
    RecordInput {
        blob: Some(blob),
        ..record(home, name)
    }
}

fn typed(mut input: RecordInput, type_name: &str) -> RecordInput {
    input.r#type = Some(type_name.to_owned());
    input
}

fn declaring(mut input: RecordInput, declares: Declarations) -> RecordInput {
    input.declares = Some(declares);
    input
}

fn root(declares: Declarations) -> RecordInput {
    declaring(
        RecordInput {
            name: "root".into(),
            ..Default::default()
        },
        declares,
    )
}

fn with_types(types: &[(&str, TypeDecl)]) -> Declarations {
    Declarations {
        types: types
            .iter()
            .map(|(name, decl)| ((*name).to_owned(), decl.clone()))
            .collect(),
        ..Default::default()
    }
}

fn field(kind: FieldKind) -> FieldDecl {
    FieldDecl::of_kind(kind)
}

fn fields(entries: &[(&str, FieldDecl)]) -> IndexMap<String, FieldDecl> {
    entries
        .iter()
        .map(|(name, decl)| ((*name).to_owned(), decl.clone()))
        .collect()
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn group(entries: &[(&str, FieldValue)]) -> FieldValue {
    FieldValue::Group(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

fn with_fields(mut input: RecordInput, entries: &[(&str, FieldValue)]) -> RecordInput {
    input.fields = entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    input
}

fn view(graph: &Graph, path: &str) -> typed_graph_core::RecordView {
    let idx = graph.resolve(&Ref::parse(path)).expect("the record exists");
    graph.view(idx, true)
}

fn codes(graph: &Graph, path: &str) -> Vec<String> {
    view(graph, path).problems.iter().map(|p| p.code.clone()).collect()
}

fn resolved(graph: &Graph, path: &str) -> (String, &'static str, Option<String>) {
    let resolved = view(graph, path).resolved;
    (resolved.name, resolved.from, resolved.declared_at)
}

fn named(name: &str) -> TypeDecl {
    TypeDecl {
        description: Some(name.into()),
        ..Default::default()
    }
}

#[gtest]
fn a_stored_type_wins_and_an_unknown_one_reads_as_generic() {
    let graph = Graph::load(vec![
        root(with_types(&[("t", named("t"))])),
        typed(record(0, "A"), "t"),
        typed(record(0, "B"), "nope"),
        typed(record(0, "C"), "view"),
    ]);

    expect_eq!(resolved(&graph, "A"), ("t".into(), "named", Some(String::new())));
    expect_eq!(resolved(&graph, "B"), ("container".into(), "generic", None));
    expect_eq!(codes(&graph, "B"), vec!["unknown_type"]);
    expect_eq!(resolved(&graph, "C"), ("view".into(), "named", None));
}

#[gtest]
fn a_match_rule_applies_below_its_node_and_not_to_it() {
    let rules = Rules {
        children: None,
        match_rules: vec![
            MatchRule {
                pattern: "Fighting/**".into(),
                media: None,
                r#type: "note".into(),
            },
            MatchRule {
                pattern: "*.pdf".into(),
                media: Some(vec!["application/pdf".into()]),
                r#type: "doc".into(),
            },
            MatchRule {
                pattern: "*".into(),
                media: None,
                r#type: "anything".into(),
            },
        ],
    };
    let declares = Declarations {
        rules: Some(rules),
        ..with_types(&[("note", named("n")), ("doc", named("d")), ("anything", named("a"))])
    };
    let graph = Graph::load(vec![
        declaring(
            RecordInput {
                name: "root".into(),
                ..Default::default()
            },
            declares.clone(),
        ),
        record(0, "Fighting"),
        record(1, "Timeline"),
        blob(0, "scan", "pdf", "application/pdf"),
        blob(0, "pic", "png", "image/png"),
        declaring(
            record(0, "Inner"),
            Declarations {
                rules: declares.rules.clone(),
                ..Default::default()
            },
        ),
        record(5, "x"),
    ]);

    expect_eq!(resolved(&graph, "Fighting").0, "anything");
    expect_eq!(resolved(&graph, "Fighting/Timeline").0, "note");
    expect_eq!(resolved(&graph, "scan").0, "doc");
    expect_eq!(resolved(&graph, "pic").0, "anything");
    // `Inner` is matched by the root's rules, and its own rules apply to `x` only after the root's don't.
    expect_eq!(resolved(&graph, "Inner").0, "anything");
    expect_eq!(resolved(&graph, "Inner/x").2, Some(String::new()));
}

#[gtest]
fn the_parents_children_pick_by_shape_and_media_then_rules_children() {
    let by_media: IndexMap<String, String> = [
        ("*/*".to_owned(), "any".to_owned()),
        ("text/*".to_owned(), "text".to_owned()),
        ("text/markdown".to_owned(), "md".to_owned()),
    ]
    .into_iter()
    .collect();
    let parent_type = TypeDecl {
        children: Some(ChildTypes::ByShape(ByShape {
            container: Some("folder".into()),
            blob: Some(BlobTypes::ByMedia(by_media)),
        })),
        ..Default::default()
    };
    let declares = with_types(&[
        ("p", parent_type),
        ("folder", named("f")),
        ("any", named("a")),
        ("text", named("t")),
        ("md", named("m")),
        ("viaRules", named("r")),
    ]);
    let plain_parent = declaring(
        typed(record(0, "Q"), "p"),
        Declarations {
            rules: Some(Rules {
                children: Some(ChildTypes::Name("viaRules".into())),
                match_rules: vec![],
            }),
            ..Default::default()
        },
    );
    let graph = Graph::load(vec![
        root(declares),
        typed(record(0, "P"), "p"),
        record(1, "dir"),
        blob(1, "a", "md", "text/markdown"),
        blob(1, "b", "txt", "text/plain"),
        blob(1, "c", "png", "image/png"),
        record(0, "Plain"),
        plain_parent,
        record(7, "viaRules"),
    ]);

    expect_eq!(
        resolved(&graph, "P/dir"),
        ("folder".into(), "parent", Some(String::new()))
    );
    expect_eq!(resolved(&graph, "P/a").0, "md");
    expect_eq!(resolved(&graph, "P/b").0, "text");
    expect_eq!(resolved(&graph, "P/c").0, "any");
    // `Q`'s type `p` gives its container children `folder`, before `Q`'s own `rules.children` is looked at.
    expect_eq!(resolved(&graph, "Q/viaRules").0, "folder");
    expect_eq!(resolved(&graph, "Plain"), ("container".into(), "generic", None));
}

#[gtest]
fn rules_children_give_the_type_when_the_parents_type_gives_none() {
    let declares = Declarations {
        rules: Some(Rules {
            children: Some(ChildTypes::Name("kid".into())),
            match_rules: vec![],
        }),
        ..with_types(&[("kid", named("k"))])
    };
    let graph = Graph::load(vec![root(declares), record(0, "A"), record(1, "B")]);

    expect_eq!(resolved(&graph, "A"), ("kid".into(), "parent", Some(String::new())));
    expect_eq!(resolved(&graph, "A/B").0, "container");
}

#[gtest]
fn a_redeclared_name_means_nothing_below() {
    let graph = Graph::load(vec![
        root(Declarations {
            fields: fields(&[("f", field(FieldKind::Text))]),
            ..with_types(&[("t", named("t")), ("u", named("u"))])
        }),
        declaring(
            record(0, "Below"),
            Declarations {
                fields: fields(&[("f", field(FieldKind::Text))]),
                ..with_types(&[("t", named("again"))])
            },
        ),
        typed(with_fields(record(1, "R"), &[("f", text("x"))]), "t"),
        typed(record(0, "Outside"), "t"),
    ]);

    expect_eq!(codes(&graph, "Below"), vec!["redeclared", "redeclared"]);
    expect_eq!(resolved(&graph, "Below/R"), ("container".into(), "generic", None));
    expect_eq!(codes(&graph, "Below/R"), vec!["unknown_type", "unknown_field"]);
    expect_eq!(resolved(&graph, "Outside").0, "t");
}

#[gtest]
fn an_inverse_colliding_with_a_field_is_redeclared() {
    let link = FieldDecl {
        inverse: Some("f".into()),
        ..field(FieldKind::Link)
    };
    let declares = Declarations {
        fields: fields(&[("f", field(FieldKind::Text)), ("l", link)]),
        ..Default::default()
    };
    let graph = Graph::load(vec![root(declares)]);

    expect_eq!(codes(&graph, ""), vec!["redeclared"]);
}

#[gtest]
fn declarations_naming_nothing_are_invalid_and_left_out() {
    let broken = TypeDecl {
        children: Some(ChildTypes::Name("ghost".into())),
        complete: vec!["nope".into(), "real".into()],
        order: Some("nope".into()),
        under: Some(vec!["nowhere".into(), "ok".into()]),
        fields: fields(&[
            ("real", field(FieldKind::Text)),
            (
                "c",
                FieldDecl {
                    choices: Some(vec!["a".into()]),
                    ..field(FieldKind::Text)
                },
            ),
            (
                "l",
                FieldDecl {
                    to: Some(vec!["ok".into()]),
                    ..field(FieldKind::Text)
                },
            ),
            (
                "g",
                FieldDecl {
                    fields: fields(&[("x", field(FieldKind::Text))]),
                    ..field(FieldKind::Text)
                },
            ),
        ]),
        ..Default::default()
    };
    let declares = Declarations {
        rules: Some(Rules {
            children: None,
            match_rules: vec![MatchRule {
                pattern: "*".into(),
                media: None,
                r#type: "ghost".into(),
            }],
        }),
        ..with_types(&[
            ("broken", broken),
            ("ok", named("ok")),
            ("container", named("built in")),
        ])
    };
    let graph = Graph::load(vec![root(declares), typed(record(0, "R"), "broken")]);

    expect_eq!(
        codes(&graph, "").iter().filter(|c| *c == "invalid_declaration").count(),
        9
    );
    let place = graph.describe(0);
    let kept = &place.types["broken"].r#type;
    expect_eq!(kept.complete.clone(), vec!["real".to_owned()]);
    expect_eq!(kept.order.clone(), None);
    expect_eq!(kept.under.clone(), Some(vec!["ok".to_owned()]));
    expect_eq!(kept.children.is_none(), true);
    expect_eq!(place.types.contains_key("container"), false);
    expect_eq!(place.rules.len(), 0);
}

fn single(kind: FieldKind) -> FieldDecl {
    field(kind)
}

fn read_one(decl: FieldDecl, value: FieldValue) -> (Value, Vec<String>) {
    let t = TypeDecl {
        fields: fields(&[("f", decl)]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(Declarations {
            source_kinds: [(
                "web".to_owned(),
                SourceKind {
                    description: "w".into(),
                },
            )]
            .into(),
            ..with_types(&[("t", t)])
        }),
        typed(with_fields(record(0, "R"), &[("f", value)]), "t"),
    ]);
    let record = view(&graph, "R");
    (
        record.fields["f"].clone(),
        // A link that leads nowhere is not what these tests are about.
        record
            .problems
            .iter()
            .map(|p| p.code.clone())
            .filter(|code| code != "broken_link")
            .collect(),
    )
}

#[gtest]
fn each_kind_is_read_plainly_when_valid_and_kept_when_not() {
    let choice = FieldDecl {
        choices: Some(vec!["a".into(), "b".into()]),
        ..single(FieldKind::Choice)
    };
    let valid = [
        (single(FieldKind::Text), text("x"), json!("x")),
        (single(FieldKind::Url), text("http://x"), json!("http://x")),
        (choice.clone(), text("a"), json!("a")),
        (
            single(FieldKind::Number),
            FieldValue::Number(Number::Integer(3)),
            json!(3),
        ),
        (single(FieldKind::Boolean), FieldValue::Boolean(true), json!(true)),
        (
            single(FieldKind::Date),
            FieldValue::Date("2026-11-30".into()),
            json!("2026-11-30"),
        ),
        (
            single(FieldKind::Datetime),
            FieldValue::Datetime("2026-11-30T10:00:00+01:00".into()),
            json!("2026-11-30T10:00:00+01:00"),
        ),
        (single(FieldKind::Link), text("A/B"), json!({"to": {"path": "A/B"}})),
        (single(FieldKind::Link), text("id:x"), json!({"to": {"id": "x"}})),
        (
            single(FieldKind::Link),
            group(&[("name", text("N")), ("note", text("why"))]),
            json!({"to": {"name": "N"}, "note": "why"}),
        ),
        (
            single(FieldKind::Link),
            group(&[("graph", text("g")), ("to", text("P"))]),
            json!({"to": {"graph": "g", "ref": {"path": "P"}}}),
        ),
        (
            single(FieldKind::Source),
            group(&[("at", text("u")), ("kind", text("web")), ("what", text("w"))]),
            json!({"at": "u", "kind": "web", "what": "w"}),
        ),
        (
            FieldDecl {
                many: true,
                ..single(FieldKind::Text)
            },
            FieldValue::Many(vec![text("a"), text("b")]),
            json!(["a", "b"]),
        ),
    ];
    for (decl, value, plain) in valid {
        let (shown, problems) = read_one(decl, value);
        expect_eq!(shown, plain);
        expect_eq!(problems, Vec::<String>::new());
    }
    let invalid = [
        (single(FieldKind::Text), FieldValue::Boolean(true)),
        (choice, text("c")),
        (single(FieldKind::Number), text("3")),
        (
            single(FieldKind::Date),
            FieldValue::LocalDatetime("2026-11-30T10:00:00".into()),
        ),
        (single(FieldKind::Datetime), FieldValue::Date("2026-11-30".into())),
        (
            single(FieldKind::Link),
            group(&[("to", text("a")), ("name", text("b"))]),
        ),
        (single(FieldKind::Source), group(&[("at", text("u"))])),
        (single(FieldKind::Text), FieldValue::Many(vec![text("a")])),
        (
            FieldDecl {
                many: true,
                ..single(FieldKind::Text)
            },
            text("a"),
        ),
        (
            FieldDecl {
                many: true,
                ..single(FieldKind::Text)
            },
            FieldValue::Many(vec![text("a"), FieldValue::Boolean(false)]),
        ),
    ];
    for (decl, value) in invalid {
        let (shown, problems) = read_one(decl, value.clone());
        expect_eq!(shown, serde_json::to_value(&value).unwrap_or_default());
        expect_eq!(problems, vec!["invalid_value"]);
    }
}

#[gtest]
fn a_source_of_an_unknown_kind_is_a_warning() {
    let (shown, problems) = read_one(
        single(FieldKind::Source),
        group(&[("at", text("u")), ("kind", text("ftp"))]),
    );

    expect_eq!(shown, json!({"at": "u", "kind": "ftp"}));
    expect_eq!(problems, vec!["unknown_source_kind"]);
}

#[gtest]
fn a_group_keeps_unknown_entries_with_a_problem_on_the_entry() {
    let decl = FieldDecl {
        fields: fields(&[("a", field(FieldKind::Number))]),
        ..single(FieldKind::Group)
    };
    let value = group(&[
        ("a", FieldValue::Number(Number::Integer(1))),
        ("z", text("?")),
        ("a2", text("x")),
    ]);
    let t = TypeDecl {
        fields: fields(&[("g", decl)]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(with_types(&[("t", t)])),
        typed(with_fields(record(0, "R"), &[("g", value)]), "t"),
    ]);

    let record = view(&graph, "R");

    expect_eq!(
        record.fields["g"],
        json!({"a": 1, "z": {"kept": "text", "value": "?"}, "a2": {"kept": "text", "value": "x"}})
    );
    let on: Vec<_> = record
        .problems
        .iter()
        .map(|p| (p.code.as_str(), p.field.as_deref()))
        .collect();
    expect_eq!(
        on,
        vec![("unknown_field", Some("g.z")), ("unknown_field", Some("g.a2"))]
    );
}

#[gtest]
fn unknown_fields_are_kept_and_declared_ones_come_first() {
    let t = TypeDecl {
        fields: fields(&[("b", field(FieldKind::Text)), ("a", field(FieldKind::Text))]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(with_types(&[("t", t)])),
        typed(
            with_fields(record(0, "R"), &[("x", text("1")), ("a", text("2")), ("b", text("3"))]),
            "t",
        ),
    ]);

    let record = view(&graph, "R");

    expect_eq!(record.fields.keys().cloned().collect::<Vec<_>>(), vec!["b", "a", "x"]);
    expect_eq!(record.fields["x"], json!({"kept": "text", "value": "1"}));
    expect_eq!(codes(&graph, "R"), vec!["unknown_field"]);
}

#[gtest]
fn built_in_parts_are_validated() {
    let mut input = with_fields(record(0, "R"), &[("id", FieldValue::Number(Number::Integer(5)))]);
    input.sources = Some(vec![group(&[("at", text("u"))])]);
    input.parent = Some(vec![text("Other"), group(&[("name", text("N")), ("note", text("n"))])]);
    let graph = Graph::load(vec![root(Declarations::default()), input]);

    let record = view(&graph, "R");

    expect_eq!(record.id, None);
    expect_eq!(record.sources, None);
    expect_eq!(record.fields["id"], json!({"kept": "number", "value": 5}));
    expect_eq!(
        record.parent[1..].to_vec(),
        vec![
            json!({"to": {"path": "Other"}}),
            json!({"to": {"name": "N"}, "note": "n"})
        ]
    );
    expect_eq!(codes(&graph, "R"), vec!["invalid_value", "invalid_value"]);
}

#[gtest]
fn defaults_fill_what_is_lacking_and_missing_lists_the_rest() {
    let t = TypeDecl {
        content: Some(Content::Blob),
        fields: fields(&[
            (
                "d",
                FieldDecl {
                    default: Some(text("dflt")),
                    ..field(FieldKind::Text)
                },
            ),
            ("m", field(FieldKind::Text)),
            ("bad", field(FieldKind::Number)),
            (
                "badd",
                FieldDecl {
                    default: Some(FieldValue::Number(Number::Integer(1))),
                    ..field(FieldKind::Number)
                },
            ),
        ]),
        complete: vec!["d".into(), "m".into(), "bad".into(), "badd".into()],
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(with_types(&[("t", t)])),
        typed(
            with_fields(record(0, "R"), &[("bad", text("x")), ("badd", text("y"))]),
            "t",
        ),
    ]);

    let record = view(&graph, "R");

    expect_eq!(record.defaulted, vec!["d"]);
    expect_eq!(record.fields["d"], json!("dflt"));
    expect_eq!(record.missing, vec!["m", "bad", "badd", "content"]);
}

#[gtest]
fn content_and_placement_warnings() {
    let none = TypeDecl {
        content: Some(Content::None),
        ..Default::default()
    };
    let md = TypeDecl {
        media: Some(vec!["text/*".into()]),
        under: Some(vec!["other".into()]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(with_types(&[("none", none), ("md", md), ("other", named("o"))])),
        typed(blob(0, "a", "pdf", "application/pdf"), "none"),
        typed(blob(0, "b", "pdf", "application/pdf"), "md"),
        typed(blob(0, "c", "md", "text/markdown"), "md"),
        record(0, "P"),
        typed(blob(4, "d", "md", "text/markdown"), "md"),
    ]);

    expect_eq!(codes(&graph, "a"), vec!["unexpected_content"]);
    expect_eq!(codes(&graph, "b"), vec!["unexpected_content", "misplaced"]);
    expect_eq!(codes(&graph, "c"), vec!["misplaced"]);
    expect_eq!(codes(&graph, "P/d"), vec!["misplaced"]);
}

#[gtest]
fn children_follow_the_order_field_with_missing_values_last() {
    let parent = TypeDecl {
        order: Some("n".into()),
        fields: fields(&[("n", field(FieldKind::Number))]),
        ..Default::default()
    };
    let child = TypeDecl {
        fields: fields(&[("n", field(FieldKind::Number))]),
        ..Default::default()
    };
    let number = |n: i64| FieldValue::Number(Number::Integer(n));
    let graph = Graph::load(vec![
        root(with_types(&[("parent", parent), ("child", child)])),
        typed(record(0, "P"), "parent"),
        typed(with_fields(record(1, "a"), &[("n", number(10))]), "child"),
        typed(with_fields(record(1, "b"), &[("n", number(2))]), "child"),
        typed(record(1, "c"), "child"),
        typed(with_fields(record(1, "d"), &[("n", text("bad"))]), "child"),
    ]);

    let paths: Vec<String> = view(&graph, "P").children.into_iter().map(|c| c.path).collect();

    expect_eq!(paths, vec!["P/b", "P/a", "P/c", "P/d"]);
}

#[gtest]
fn a_reserved_field_name_is_dropped_and_a_reserved_key_is_invalid() {
    let t = TypeDecl {
        fields: fields(&[("name", field(FieldKind::Text)), ("ok", field(FieldKind::Text))]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(Declarations {
            fields: fields(&[("path", field(FieldKind::Text))]),
            ..with_types(&[("t", t)])
        }),
        typed(
            with_fields(record(0, "R"), &[("name", text("x")), ("ok", text("y"))]),
            "t",
        ),
    ]);

    let record = view(&graph, "R");

    expect_eq!(codes(&graph, ""), vec!["invalid_declaration", "invalid_declaration"]);
    expect_eq!(record.fields["name"], json!({"kept": "text", "value": "x"}));
    expect_eq!(record.fields["ok"], json!("y"));
    expect_eq!(codes(&graph, "R"), vec!["invalid_value"]);
}

#[gtest]
fn only_the_built_in_replaces_gives_the_inverse_replaced_by() -> Result<()> {
    let supersedes = FieldDecl {
        many: true,
        inverse: Some("replaced by".into()),
        ..field(FieldKind::Link)
    };
    let graph = Graph::load(vec![
        root(Declarations {
            fields: fields(&[("supersedes", supersedes), ("Replaced by", field(FieldKind::Text))]),
            ..Default::default()
        }),
        with_fields(record(0, "New"), &[("supersedes", FieldValue::Many(vec![text("Old")]))]),
        with_fields(record(0, "Old"), &[("replaced by", text("x"))]),
    ]);
    let options = QueryOptions {
        scope: None,
        service: false,
        now: "2026-01-01T00:00[UTC]".parse().or_fail()?,
    };

    expect_eq!(codes(&graph, ""), vec!["invalid_declaration", "invalid_declaration"]);
    expect_eq!(view(&graph, "Old").inverses.len(), 0);
    expect_eq!(
        graph.query("where replaced_by is set", &options).or_fail()?,
        Vec::<usize>::new()
    );
    expect_eq!(graph.search("Old", &SearchOptions::default()).len(), 2);
    Ok(())
}

#[gtest]
fn an_invalid_default_is_reported_once_where_it_is_declared() {
    let bad = FieldDecl {
        default: Some(text("not a number")),
        ..field(FieldKind::Number)
    };
    let t = TypeDecl {
        fields: fields(&[("n", bad)]),
        ..Default::default()
    };
    let graph = Graph::load(vec![
        root(with_types(&[("t", t)])),
        typed(record(0, "A"), "t"),
        typed(record(0, "B"), "t"),
    ]);

    expect_eq!(codes(&graph, ""), vec!["invalid_declaration"]);
    expect_eq!(codes(&graph, "A"), Vec::<String>::new());
    expect_eq!(view(&graph, "A").defaulted, Vec::<String>::new());
}
