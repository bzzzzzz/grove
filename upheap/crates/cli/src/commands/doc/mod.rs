//! The document commands: their args and flows, and what they share.

pub mod add;
pub mod comment;
pub mod comments;
pub mod diff;
mod images;
pub mod list;
pub mod reply;
pub mod revise;
pub mod show;

use api_types::common::UserRefDto;
use api_types::documents::{
    DocumentCommentAddedDto, DocumentCommentListDto, DocumentDiffDto, DocumentDto, DocumentImageDto,
    DocumentVersionDto, PublishDocumentDto,
};
use std::path::{Path, PathBuf};

use clap::Args;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use self::images::upload_local_images;
use crate::client::{ClientError, Fetched};
use crate::commands::heap_api::{HeapApi, read_text_file};
use crate::commands::item::common::locate_part;
use crate::commands::{HeapArgs, UsageError};
use crate::lookup::{PartKind, PartName};
use crate::output::{Cell, Output};
use crate::{App, CliError};

impl HeapApi {
    /// `POST` of `body` to `resource` under the item with `key`, which the user typed as `typed`: its documents, or
    /// the versions of one. A `404` is the item (or, for a version, the document `document`) not being there.
    pub async fn post_document(
        &self,
        typed: &str,
        key: &str,
        document: Option<u32>,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<DocumentVersionDto>, CliError> {
        let number = document.map(|number| number.to_string());
        let mut resource = vec!["items", key, "documents"];
        if let Some(number) = &number {
            resource.extend([number.as_str(), "versions"]);
        }
        self.client
            .post(&self.path(&resource), body)
            .await
            .map_err(|err| match document {
                Some(number) => self.missing_document(err, || document_name(key, number, None)),
                None => self.missing_item(typed, err),
            })
    }

    /// `POST` of an image's `bytes` to the images of the item with `key`, which the user typed as `typed`. A `404` is
    /// the item not being there.
    pub async fn post_document_image(
        &self,
        typed: &str,
        key: &str,
        bytes: Vec<u8>,
    ) -> Result<DocumentImageDto, CliError> {
        self.client
            .post_bytes(&self.path(&["items", key, "images"]), bytes)
            .await
            .map(|uploaded| uploaded.value)
            .map_err(|err| self.missing_item(typed, err))
    }

    /// `GET` of `resource` under the documents of the item with `key`, which the user typed as `typed`. A `404` is
    /// the item not being there when `document` is `None`, else the document or version.
    pub async fn get_documents<T: DeserializeOwned>(
        &self,
        typed: &str,
        key: &str,
        document: Option<(u32, Option<u32>)>,
    ) -> Result<Fetched<T>, CliError> {
        let number = document.map(|(number, _)| number.to_string());
        let version = document.and_then(|(_, version)| version);
        let mut resource = vec!["items", key, "documents"];
        if let Some(number) = &number {
            resource.push(number.as_str());
        }
        self.client
            .get(&self.path(&resource), &[("version", version)])
            .await
            .map_err(|err| match document {
                Some((number, version)) => self.missing_document(err, || document_name(key, number, version)),
                None => self.missing_item(typed, err),
            })
    }

    /// `GET` of the comments of document `document` of the item with `key`, or with `since_version` only the threads
    /// the server finds new since that version. A `404` is the item, the document or that version not being there.
    pub async fn get_document_comments(
        &self,
        key: &str,
        document: u32,
        since_version: Option<u32>,
    ) -> Result<Fetched<DocumentCommentListDto>, CliError> {
        let path = ["items", key, "documents", &document.to_string(), "comments"];
        self.client
            .get(&self.path(&path), &[("since_version", since_version)])
            .await
            .map_err(|err| self.missing_document(err, || document_name(key, document, since_version)))
    }

    /// `GET` of what changed in document `document` of the item with `key` from version `from` to version `to`, the
    /// server choosing the one left out. A `404` is the item, the document or a version not being there, which the
    /// server doesn't tell apart.
    pub async fn get_document_diff(
        &self,
        key: &str,
        document: u32,
        from: Option<u32>,
        to: Option<u32>,
    ) -> Result<Fetched<DocumentDiffDto>, CliError> {
        let path = ["items", key, "documents", &document.to_string(), "diff"];
        self.client
            .get(&self.path(&path), &[("from", from), ("to", to)])
            .await
            .map_err(|err| {
                self.missing_document(err, || match (from, to) {
                    (Some(from), Some(to)) => format!("{key}.d{document} v{from} or v{to}"),
                    (version, None) | (None, version) => document_name(key, document, version),
                })
            })
    }

    /// `POST` of `body` to the comments of document `document` of the item with `key`, or when `reply_to` is a
    /// comment's number to the replies of that comment. A `404` is the item, the document or the comment not being
    /// there, which the server doesn't tell apart.
    pub async fn post_document_comment(
        &self,
        key: &str,
        document: u32,
        reply_to: Option<u32>,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<DocumentCommentAddedDto>, CliError> {
        let number = document.to_string();
        let comment = reply_to.map(|comment| comment.to_string());
        let mut resource = vec!["items", key, "documents", number.as_str(), "comments"];
        if let Some(comment) = &comment {
            resource.extend([comment.as_str(), "replies"]);
        }
        self.client.post(&self.path(&resource), body).await.map_err(|err| {
            self.missing_document(err, || match reply_to {
                Some(comment) => format!("{key}.d{document} c{comment}"),
                None => document_name(key, document, None),
            })
        })
    }

    /// `err`, with a `404` reported as the document, the version or the comment called `name` not being there.
    fn missing_document(&self, err: ClientError, name: impl FnOnce() -> String) -> CliError {
        if err.is_not_found() {
            CliError::NoSuchDocument {
                name: name(),
                heap: self.heap.to_string(),
            }
        } else {
            err.into()
        }
    }

    /// The link to document `document` of the item `key`, which the web app opens at its latest version.
    pub fn document_link(&self, key: &str, document: u32) -> String {
        format!(
            "{}/h/{}/{key}/d{document}",
            self.client.server().as_str().trim_end_matches('/'),
            self.heap
        )
    }
}

/// The document `typed` names, the calls in its heap and its item's key: what the commands that read one start with.
async fn open_document(typed: &str, heap: &HeapArgs, app: &App) -> Result<(PartName, HeapApi, String), CliError> {
    let name = PartName::parse(PartKind::Document, typed)?;
    let (api, key) = locate_part(&name, heap, app)?.open(&heap.shared, app).await?;
    Ok((name, api, key))
}

/// `k3x9a.d1`, or `k3x9a.d1 v2` for a version of it.
fn document_name(key: &str, number: u32, version: Option<u32>) -> String {
    let version = version.map(|version| format!(" v{version}")).unwrap_or_default();
    format!("{key}.d{number}{version}")
}

/// What `doc add` and `doc revise` publish.
#[derive(Args, Debug)]
pub struct PublicationArgs {
    /// Read the Markdown from this file, or from stdin for `-`
    #[arg(long, value_name = "FILE")]
    pub file: String,
    /// The title. Without it, the first `# ` heading of the file
    #[arg(long, value_name = "TITLE")]
    pub title: Option<String>,
}

/// Publishes `publication`, read with the directory its relative image paths start from, on the item with `key` (typed
/// as `typed`): as the next version of `document`, or as a new document. The images it names are uploaded first. Human
/// output names the version and gives the document's link; `--quiet` prints the document's name and `--json` the
/// server's body.
async fn publish(
    api: &HeapApi,
    (typed, key): (&str, &str),
    document: Option<u32>,
    (mut publication, base_dir): (PublishDocumentDto, PathBuf),
    app: &App,
    out: &mut Output,
) -> Result<(), CliError> {
    publication.source = upload_local_images(api, typed, key, &base_dir, &app.env, &publication.source).await?;
    let published = api.post_document(typed, key, document, &publication).await?;
    let number = document.unwrap_or(published.value.document.number);
    let name = document_name(key, number, None);
    let line = format!(
        "Published {name} v{}: {}",
        published.value.number,
        api.document_link(key, number)
    );
    out.result(&published.body, Some(&name), &line)?;
    Ok(())
}

/// The title and Markdown to publish from `--file` and `--title`: the title is `--title`, else the rest of the first
/// line of the source that starts with `# `. The server trims it and limits it. With them, the directory the
/// source's relative image paths start from: the file's, or the current one for stdin.
pub(super) async fn read_publication(
    args: PublicationArgs,
    app: &App,
) -> Result<(PublishDocumentDto, PathBuf), CliError> {
    let PublicationArgs { file, title } = args;
    let source = read_text_file(&file, "--file", app).await?;
    let title = match title.or_else(|| heading_title(&source)) {
        Some(title) => title,
        None => return Err(UsageError::NoDocumentTitle.into()),
    };
    let base_dir = match Path::new(&file).parent() {
        Some(dir) if file != "-" && !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Ok((PublishDocumentDto { title, source }, base_dir))
}

/// The rest of the first line of `source` that starts with `# `.
fn heading_title(source: &str) -> Option<String> {
    source
        .lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(str::to_owned)
}

/// Whether names of authors carry a mark of who they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuthorMarks {
    /// Names only, as the commands print them.
    Off,
    /// Marked as `the person`, `the person's agent` or `unknown`, so an agent can tell the person's word from its own.
    On,
}

impl AuthorMarks {
    /// The marks a command prints authors with in human output: on inside a run (`UPHEAP_RUN` set) or a run's review
    /// (`UPHEAP_REVIEW` set), off outside both. The briefs of a run and of a review have them on too.
    pub(crate) fn for_run(app: &App) -> Self {
        if in_agent_run(app) { Self::On } else { Self::Off }
    }
}

/// Whether an agent runs the command: inside a run or a run's review.
fn in_agent_run(app: &App) -> bool {
    app.env.run.is_some() || app.env.review.is_some()
}

/// Who published a version: the person, or `Ada's agent` for a run, as the web app names them. With marks, the mark
/// comes first: `(the person) Ada`, `(the person's agent) Ada's agent`.
pub(crate) fn publisher(created_by: Option<&UserRefDto>, run_id: Option<Uuid>, marks: AuthorMarks) -> String {
    let name = created_by.map_or("Someone", |user| user.display_name.as_str());
    let agent = if run_id.is_some() { "'s agent" } else { "" };
    match author_mark(created_by, run_id, marks) {
        Some(mark) => format!("({mark}) {name}{agent}"),
        None => format!("{name}{agent}"),
    }
}

/// The mark for an author, or `None` without marks. An author who isn't recorded is `unknown`, never the person.
pub(crate) fn author_mark(
    created_by: Option<&UserRefDto>,
    run_id: Option<Uuid>,
    marks: AuthorMarks,
) -> Option<&'static str> {
    match (marks, created_by, run_id) {
        (AuthorMarks::Off, ..) => None,
        (AuthorMarks::On, _, Some(_)) => Some("the person's agent"),
        (AuthorMarks::On, Some(_), None) => Some("the person"),
        (AuthorMarks::On, None, None) => Some("unknown"),
    }
}

/// A comment's number as typed, `c3` or `3`. For a clap argument.
pub(super) fn parse_comment_number(raw: &str) -> Result<u32, String> {
    let digits = raw.strip_prefix('c').unwrap_or(raw);
    digits
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| digits.parse::<u32>().ok().filter(|number| *number > 0))
        .flatten()
        .ok_or_else(|| format!("not a comment number: {raw}; give c3 or 3"))
}

/// A row for each document of the item `key`: its name, its latest title, its latest version and who published that,
/// with when, and how many comments it has, as `3 comments, 1 new` (new since its latest version was published), or
/// nothing when it has none, the publisher marked as `marks` says. `doc list` and `item show` print these.
pub(crate) fn document_rows(key: &str, documents: &[DocumentDto], marks: AuthorMarks) -> Vec<Vec<Cell>> {
    documents
        .iter()
        .filter_map(|document| {
            let latest = document.versions.last()?;
            Some(vec![
                Cell::new(format!("{key}.d{}", document.number)),
                Cell::new(latest.title.clone()),
                Cell::new(format!("v{}", latest.number)),
                Cell::new(format!(
                    "{}, {}",
                    publisher(latest.created_by.as_ref(), latest.run_id, marks),
                    latest.created_label
                )),
                Cell::new(comment_count(document)),
            ])
        })
        .collect()
}

fn comment_count(document: &DocumentDto) -> String {
    let all = match document.comments {
        0 => return String::new(),
        1 => "1 comment".to_owned(),
        count => format!("{count} comments"),
    };
    if document.new_comments > 0 {
        format!("{all}, {} new", document.new_comments)
    } else {
        all
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use uuid::Uuid;

    use super::{AuthorMarks, heading_title, parse_comment_number, publisher};
    use crate::commands::comment::entry_lines;
    use api_types::common::UserRefDto;

    fn user(id: u128, name: &str) -> UserRefDto {
        UserRefDto {
            id: Uuid::from_u128(id),
            display_name: name.to_owned(),
        }
    }

    #[gtest]
    fn marks_tell_the_person_from_their_agent_and_from_an_unknown_author() {
        let ada = user(1, "Ada");
        let run = Some(Uuid::from_u128(9));

        expect_that!(publisher(Some(&ada), None, AuthorMarks::On), eq("(the person) Ada"));
        expect_that!(
            publisher(Some(&ada), run, AuthorMarks::On),
            eq("(the person's agent) Ada's agent")
        );
        expect_that!(publisher(None, None, AuthorMarks::On), eq("(unknown) Someone"));
        expect_that!(publisher(Some(&ada), None, AuthorMarks::Off), eq("Ada"));
        expect_that!(publisher(Some(&ada), run, AuthorMarks::Off), eq("Ada's agent"));
        expect_that!(publisher(None, None, AuthorMarks::Off), eq("Someone"));
    }

    #[gtest]
    fn a_comments_head_line_carries_the_mark_only_when_asked() {
        let by = user(2, "Ada");

        expect_that!(
            entry_lines(3, Some(&by), None, "14:02", "Hi", AuthorMarks::On),
            elements_are![eq("c3  (the person) Ada, 14:02"), eq("    Hi")]
        );
        expect_that!(
            entry_lines(3, Some(&by), None, "14:02", "Hi", AuthorMarks::Off),
            elements_are![eq("c3  Ada, 14:02"), eq("    Hi")]
        );
    }

    #[gtest]
    fn a_comment_is_given_as_c3_or_3_and_nothing_else() {
        expect_that!(parse_comment_number("c3"), ok(eq(&3)));
        expect_that!(parse_comment_number("12"), ok(eq(&12)));
        for bad in ["", "c", "0", "c0", "+3", "cc3", "C3", "3x", "-1", "99999999999"] {
            expect_that!(parse_comment_number(bad), err(anything()));
        }
    }

    #[gtest]
    fn the_title_is_the_rest_of_the_first_line_that_starts_with_a_hash_and_a_space() {
        expect_that!(
            heading_title("Intro\n## Not this\n# The *new* plan\n# Nor this\n"),
            some(eq("The *new* plan"))
        );
    }

    #[gtest]
    fn a_source_without_such_a_line_has_no_title() {
        expect_that!(heading_title("## Two hashes\n#nospace\ntext\n"), none());
    }
}
