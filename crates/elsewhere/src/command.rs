//! What may be asked of a graph elsewhere. It is data and not a command line, so no request can name another graph,
//! another option or another program: the arguments are written here, each value bound to its option or after `--`.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::PathBuf;

/// A command of `grove` on one graph.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Get {
        reference: String,
        #[serde(default)]
        service: bool,
    },
    Tree {
        reference: Option<String>,
        depth: Option<usize>,
        #[serde(default)]
        service: bool,
    },
    Describe {
        reference: Option<String>,
    },
    Check {
        reference: Option<String>,
        #[serde(default)]
        service: bool,
    },
    Query {
        query: String,
        scope: Option<String>,
        #[serde(default)]
        service: bool,
    },
    Search {
        text: String,
        scope: Option<String>,
        #[serde(default)]
        types: Vec<String>,
        #[serde(default)]
        service: bool,
        #[serde(default)]
        replaced: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    Apply {
        /// The JSON that `apply` takes on its input, as it is.
        edits: String,
        #[serde(default)]
        dry_run: bool,
        /// Each as `REF=REV`.
        #[serde(default)]
        revisions: Vec<String>,
        author: Option<String>,
        reason: Option<String>,
        /// Who wrote the edits.
        writer: Option<Writer>,
    },
    CaptureText {
        text: String,
        note: Option<String>,
        #[serde(default)]
        tell: bool,
    },
    /// Where the classifier stands on the graph, which Grove.app shows beside it.
    ClassifierStatus {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Writer {
    Person,
    Agent,
}

/// What is said of a file or folder that is captured. It goes ahead of the file itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureOptions {
    pub note: Option<String>,
    #[serde(default)]
    pub tell: bool,
}

/// What `grove` hands to `grove-remote` on its input.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Handed {
    Command(Command),
    /// A file or folder of this computer, by its full path.
    Capture {
        path: PathBuf,
        options: CaptureOptions,
    },
}

impl Command {
    /// The command's arguments after `--graph <root>`, and what goes on its input.
    pub fn arguments(&self) -> (Vec<OsString>, Option<&str>) {
        let mut line = Line::default();
        let input = match self {
            Command::Get { reference, service } => {
                line.word("get").flag("--service", *service).last(Some(reference));
                None
            }
            Command::Tree {
                reference,
                depth,
                service,
            } => {
                let depth = depth.map(|depth| depth.to_string());
                line.word("tree").option("--depth", depth.as_deref());
                line.flag("--service", *service).last(reference.as_deref());
                None
            }
            Command::Describe { reference } => {
                line.word("describe").last(reference.as_deref());
                None
            }
            Command::Check { reference, service } => {
                line.word("check")
                    .flag("--service", *service)
                    .last(reference.as_deref());
                None
            }
            Command::Query { query, scope, service } => {
                line.word("query").option("--scope", scope.as_deref());
                line.flag("--service", *service).last(Some(query));
                None
            }
            Command::Search {
                text,
                scope,
                types,
                service,
                replaced,
                by,
            } => {
                line.word("search").option("--scope", scope.as_deref());
                for one in types {
                    line.option("--type", Some(one));
                }
                line.flag("--service", *service).flag("--replaced", *replaced);
                line.option("--by", by.as_deref());
                line.last(Some(text));
                None
            }
            Command::Apply {
                edits,
                dry_run,
                revisions,
                author,
                reason,
                writer,
            } => {
                line.word("apply").flag("--dry-run", *dry_run);
                for one in revisions {
                    line.option("--revision", Some(one));
                }
                line.option("--author", author.as_deref())
                    .option("--reason", reason.as_deref())
                    .option(
                        "--as",
                        writer.map(|writer| match writer {
                            Writer::Person => "person",
                            Writer::Agent => "agent",
                        }),
                    );
                Some(edits.as_str())
            }
            Command::CaptureText { text, note, tell } => {
                line.word("capture").option("--text", Some(text));
                line.option("--note", note.as_deref()).flag("--tell", *tell);
                None
            }
            Command::ClassifierStatus {} => {
                line.word("classify").word("status");
                None
            }
        };
        (line.0, input)
    }

    /// Whether it only reads what the graph's records say. Told of each, so a new one is thought about.
    pub fn only_reads(&self) -> bool {
        match self {
            Command::Get { .. }
            | Command::Tree { .. }
            | Command::Describe { .. }
            | Command::Check { .. }
            | Command::Query { .. }
            | Command::Search { .. } => true,
            Command::Apply { .. } | Command::CaptureText { .. } | Command::ClassifierStatus {} => false,
        }
    }

    /// Whether it changes the graph: without an answer, it isn't known whether it was done.
    pub fn writes(&self) -> bool {
        matches!(
            self,
            Command::Apply { dry_run: false, .. } | Command::CaptureText { .. }
        )
    }
}

impl CaptureOptions {
    /// The options of `grove capture`.
    pub fn arguments(&self) -> Vec<OsString> {
        let mut line = Line::default();
        line.option("--note", self.note.as_deref()).flag("--tell", self.tell);
        line.0
    }
}

#[derive(Default)]
struct Line(Vec<OsString>);

impl Line {
    fn word(&mut self, word: &str) -> &mut Line {
        self.0.push(word.into());
        self
    }

    fn flag(&mut self, name: &str, is_on: bool) -> &mut Line {
        if is_on {
            self.0.push(name.into());
        }
        self
    }

    /// As one argument, so the value can't be read as an option of its own.
    fn option(&mut self, name: &str, value: Option<&str>) -> &mut Line {
        if let Some(value) = value {
            self.0.push(format!("{name}={value}").into());
        }
        self
    }

    /// After `--`, for the same reason.
    fn last(&mut self, value: Option<&str>) {
        if let Some(value) = value {
            self.0.extend(["--".into(), value.into()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn no_value_can_be_read_as_an_option() {
        let evil = "--graph=/other".to_owned();
        let search = Command::Search {
            text: evil.clone(),
            scope: Some(evil.clone()),
            types: vec![evil.clone()],
            service: false,
            replaced: true,
            by: Some(evil.clone()),
        };
        let capture = Command::CaptureText {
            text: evil.clone(),
            note: Some(evil.clone()),
            tell: true,
        };

        expect_eq!(
            search.arguments().0,
            [
                "search",
                "--scope=--graph=/other",
                "--type=--graph=/other",
                "--replaced",
                "--by=--graph=/other",
                "--",
                "--graph=/other"
            ]
        );
        expect_eq!(
            capture.arguments().0,
            ["capture", "--text=--graph=/other", "--note=--graph=/other", "--tell"]
        );
    }

    #[gtest]
    fn a_command_or_a_field_that_is_not_known_is_refused() {
        for text in [
            r#"{"ask": {"question": "x"}}"#,
            r#"{"get": {"reference": "a", "graph": "/other"}}"#,
        ] {
            expect_true!(serde_json::from_str::<Command>(text).is_err(), "{text}");
        }
        expect_that!(
            serde_json::from_str::<Command>(r#"{"get": {"reference": "a"}}"#),
            ok(eq(&Command::Get {
                reference: "a".to_owned(),
                service: false
            }))
        );
    }
}
