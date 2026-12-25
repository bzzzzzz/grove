//! A record's own file: where it is, and how its content is sent and shown.

use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("the record's path leaves the graph")]
    Escapes,
    #[error("the record's file can't be read")]
    Io(#[from] io::Error),
}

/// The file that holds the record at `path` with the content's `extension`, under the graph's `root`. A record with
/// children is a folder, and its own file is in it, named as it is: `<path>/<name>.<ext>`. Every segment of the path
/// is a name, so one that is empty, `.` or `..`, or that holds a separator, is refused; and so is a file that, its
/// links followed, is outside the graph.
pub fn own_file(root: &Path, path: &str, name: &str, extension: Option<&str>) -> Result<PathBuf, FileError> {
    let plain =
        |segment: &str| !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['\\', '\0']);
    if !plain(name) || (!path.is_empty() && !path.split('/').all(plain)) {
        return Err(FileError::Escapes);
    }
    let with_extension = |file: PathBuf| match extension {
        Some(extension) if plain(extension) && !extension.contains('/') => {
            let mut file = file.into_os_string();
            file.push(".");
            file.push(extension);
            Ok(PathBuf::from(file))
        }
        Some(_) => Err(FileError::Escapes),
        None => Ok(file),
    };
    let at = root.join(path);
    let file = if at.is_dir() {
        with_extension(at.join(name))?
    } else {
        with_extension(at)?
    };
    let root = root.canonicalize()?;
    let file = file.canonicalize()?;
    if !file.starts_with(&root) || file.components().any(|part| part == Component::ParentDir) {
        return Err(FileError::Escapes);
    }
    Ok(file)
}

/// How a record's text is shown: as Markdown, or as plain text in a code block for any other `text/*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Markdown,
    Plain,
}

impl TextKind {
    /// `None` for a media type that isn't text.
    pub fn of(media: &str) -> Option<TextKind> {
        match media {
            "text/markdown" => Some(TextKind::Markdown),
            _ if media.starts_with("text/") => Some(TextKind::Plain),
            _ => None,
        }
    }

    /// The same, also for a file known as text by its name: `application/json`, or a `.sql`, whose media type says no more
    /// than that it is some file. `is_text` tells whether what is in it is text.
    pub fn of_file(media: &str, extension: Option<&str>) -> Option<TextKind> {
        let is_known = || {
            let extension = extension.unwrap_or_default().to_ascii_lowercase();
            TEXT_EXTENSIONS.binary_search(&extension.as_str()).is_ok()
        };
        TextKind::of(media).or_else(|| is_known().then_some(TextKind::Plain))
    }

    /// The text in a file's bytes. A Markdown file's block of fields is the record's fields, not its text, so it is left
    /// out.
    pub fn text(self, bytes: &[u8]) -> String {
        let contents = String::from_utf8_lossy(bytes);
        match self {
            TextKind::Markdown => without_block(&contents).to_owned(),
            TextKind::Plain => contents.into_owned(),
        }
    }
}

/// The extensions of text files that `mime_guess` doesn't give a `text/*`, in order.
const TEXT_EXTENSIONS: [&str; 41] = [
    "bat",
    "bib",
    "cfg",
    "cjs",
    "cmake",
    "env",
    "fish",
    "go",
    "gql",
    "gradle",
    "graphql",
    "java",
    "json",
    "json5",
    "jsonc",
    "jsonl",
    "jsx",
    "kt",
    "latex",
    "lock",
    "mdx",
    "mjs",
    "org",
    "php",
    "plist",
    "properties",
    "ps1",
    "rb",
    "rst",
    "scala",
    "scss",
    "sh",
    "sql",
    "svelte",
    "swift",
    "tex",
    "tf",
    "ts",
    "tsx",
    "vue",
    "zsh",
];

/// Whether a file's bytes are text: UTF-8 with no NUL. So a `.ts` that is a video isn't.
pub fn is_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}

/// `contents` after the `+++` block of fields that opens a Markdown file, which is all of it when it has none. Lines end
/// in LF or CRLF, as for `grove` (crates/core/src/front_matter.rs).
fn without_block(contents: &str) -> &str {
    let is_mark = |line: &str| line.trim_end_matches(['\r', '\n']) == "+++";
    let mut lines = contents.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| is_mark(line) && line.ends_with('\n')) else {
        return contents;
    };
    let mut offset = first.len();
    for line in lines {
        offset += line.len();
        if is_mark(line) {
            return &contents[offset..];
        }
    }
    contents
}

/// The media types a browser shows inline as an image and that run nothing. SVG isn't one: it can hold script.
pub const INLINE: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The content of the record named `name`, as bytes. It is never run as a page: `nosniff`, a policy that allows nothing
/// in a sandbox, and every type but a few images saved, not shown.
pub fn response(media: &str, name: &str, extension: Option<&str>, bytes: Vec<u8>) -> Response {
    let content_type = HeaderValue::from_str(media).unwrap_or(HeaderValue::from_static("application/octet-stream"));
    let disposition = if INLINE.contains(&media) {
        HeaderValue::from_static("inline")
    } else {
        named("attachment", name, extension)
    };
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    (headers, bytes).into_response()
}

/// A `Content-Disposition` of this kind, `inline` or `attachment`, with the file's name.
fn named(kind: &'static str, name: &str, extension: Option<&str>) -> HeaderValue {
    let name = match extension {
        Some(extension) => format!("{name}.{extension}"),
        None => name.to_owned(),
    };
    let encoded = utf8_percent_encode(&name, NON_ALPHANUMERIC);
    HeaderValue::from_str(&format!("{kind}; filename*=UTF-8''{encoded}")).unwrap_or(HeaderValue::from_static(kind))
}

/// The media type of a PDF, which `pdf` shows.
pub const PDF: &str = "application/pdf";

/// The PDF of the record named `name`, to be shown by the browser's own viewer, in a frame of the app's pages or in a
/// tab. The viewer runs apart from the page's origin, and `nosniff` with the type keeps a file that is no PDF from being
/// read as a page. It has no `sandbox`, in which a browser shows no PDF.
pub fn pdf(name: &str, extension: Option<&str>, bytes: Vec<u8>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static(PDF)),
        (header::CONTENT_DISPOSITION, named("inline", name, extension)),
        (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        (header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN")),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("frame-ancestors 'self'"),
        ),
        (header::REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
    ];
    (headers, bytes).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::fs;

    #[gtest]
    fn the_text_is_what_follows_the_block() {
        expect_that!(without_block("+++\ntype = \"x\"\n+++\nbody\n"), eq("body\n"));
        expect_that!(without_block("+++\ntype = \"x\"\n+++\n"), eq(""));
        expect_that!(without_block("+++\r\ntype = \"x\"\r\n+++\r\nbody\r\n"), eq("body\r\n"));
        expect_that!(without_block("no block\n"), eq("no block\n"));
        expect_that!(without_block("+++\nnever closed\n"), eq("+++\nnever closed\n"));
    }

    #[gtest]
    fn a_file_is_text_by_its_media_type_or_its_extension() {
        expect_true!(TEXT_EXTENSIONS.is_sorted());
        expect_that!(
            TextKind::of_file("text/markdown", Some("md")),
            some(eq(TextKind::Markdown))
        );
        expect_that!(
            TextKind::of_file("application/json", Some("JSON")),
            some(eq(TextKind::Plain))
        );
        expect_that!(TextKind::of_file("application/pdf", Some("pdf")), none());
        expect_that!(TextKind::of_file("application/octet-stream", None), none());
        expect_true!(is_text("é\r\n".as_bytes()));
        expect_false!(is_text(b"caf\xe9"));
        expect_false!(is_text(b"G\0"));
    }

    #[gtest]
    fn a_record_with_children_has_its_file_in_its_folder() -> googletest::Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir_all(dir.path().join("Projects/Alpha"))?;
        fs::write(dir.path().join("Projects/Alpha/Alpha.md"), "a")?;
        fs::write(dir.path().join("Projects/Beta.md"), "b")?;

        let alpha = own_file(dir.path(), "Projects/Alpha", "Alpha", Some("md"))?;
        let beta = own_file(dir.path(), "Projects/Beta", "Beta", Some("md"))?;

        expect_that!(fs::read_to_string(alpha)?, eq("a"));
        expect_that!(fs::read_to_string(beta)?, eq("b"));
        Ok(())
    }

    #[gtest]
    fn a_path_out_of_the_graph_is_refused() -> googletest::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("graph");
        fs::create_dir(&root)?;
        fs::write(dir.path().join("secret.txt"), "s")?;
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("link.txt"))?;

        for (path, name, extension) in [
            ("../secret", "secret", Some("txt")),
            ("a/../../secret", "secret", Some("txt")),
            ("", "..", None),
            ("secret", "secret", Some("/../../secret.txt")),
            ("link", "link", Some("txt")),
        ] {
            expect_that!(
                own_file(&root, path, name, extension),
                err(matches_pattern!(FileError::Escapes)),
                "{path}"
            );
        }
        Ok(())
    }
}
