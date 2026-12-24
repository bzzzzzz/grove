//! What the page shows of a record's file.

use super::serve::Refused;
use super::thumbnail;
use crate::graph::{Content, Record, Tg};
use axum::http::StatusCode;
use axum::response::Response;
use grove_local::blocks;
use grove_local::record_file::{self, INLINE, TextKind};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// The longest text that is shown.
const LONGEST_TEXT: u64 = 1 << 20;

/// The largest picture that is sent as it is.
const LARGEST_IMAGE: u64 = 64 << 20;

/// A record's own file.
struct Held<'a> {
    file: PathBuf,
    size: u64,
    content: &'a Content,
}

fn find<'a>(grove: &Tg, record: &'a Record) -> Result<Held<'a>, Refused> {
    let content = record
        .content
        .as_ref()
        .ok_or_else(|| Refused::missing("The record holds no file."))?;
    let file = record_file::own_file(&grove.root, &record.path, &record.name, extension(content))?;
    let size = fs::metadata(&file).map_err(record_file::FileError::Io)?.len();
    Ok(Held { file, size, content })
}

fn extension(content: &Content) -> Option<&str> {
    Some(content.extension.as_str()).filter(|extension| !extension.is_empty())
}

fn is_image(held: &Held) -> bool {
    INLINE.contains(&held.content.media_type.as_str()) && held.size <= LARGEST_IMAGE
}

/// What to show of the record: its `text`, the `image` it is, a `thumbnail` to ask for, only its `file`'s name and size,
/// or that it is a `folder` and how many it holds.
pub fn describe(grove: &Tg, path: &str) -> Result<Value, Refused> {
    let record = grove.get(path)?;
    if record.content.is_none() {
        return Ok(json!({"shown": "folder", "holds": record.children.len()}));
    }
    let held = find(grove, &record)?;
    let name = match extension(held.content) {
        Some(extension) => format!("{}.{extension}", record.name),
        None => record.name.clone(),
    };
    let mut answer = json!({"name": name, "size": held.size, "path": record.path});
    let shown = match TextKind::of(&held.content.media_type) {
        Some(kind) if held.size <= LONGEST_TEXT => {
            let bytes = fs::read(&held.file).map_err(record_file::FileError::Io)?;
            let text = kind.text(&bytes);
            if kind == TextKind::Markdown {
                answer["blocks"] = json!(blocks::parts(&text));
            } else {
                answer["text"] = json!(text);
            }
            // A folder's own file is in it, so its text's relative links are read from the record itself.
            answer["folder"] = json!(grove.root.join(&record.path).is_dir());
            "text"
        }
        None if is_image(&held) => "image",
        None if held.size <= thumbnail::LARGEST_FILE => "thumbnail",
        _ => "file",
    };
    answer["shown"] = json!(shown);
    Ok(answer)
}

/// The bytes of the image that the record at `path` is; or at `or`, where a link in a text leads when the first finds
/// nothing. Nothing but an image is sent.
pub fn image(grove: &Tg, path: &str, or: Option<&str>) -> Result<Response, Refused> {
    let record = match (grove.get(path), or) {
        (Err(crate::Failure::Tg { code: 4, .. }), Some(or)) => grove.get(or),
        (found, _) => found,
    }?;
    let held = find(grove, &record)?;
    if !is_image(&held) {
        return Err(Refused::missing("The record is no image that a browser shows."));
    }
    let bytes = fs::read(&held.file).map_err(record_file::FileError::Io)?;
    Ok(record_file::response(
        &held.content.media_type,
        &record.name,
        extension(held.content),
        bytes,
    ))
}

/// The thumbnail of the record's file.
pub fn picture(grove: &Tg, path: &str, copies: &Path) -> Result<Response, Refused> {
    let record = grove.get(path)?;
    let held = find(grove, &record)?;
    let none = || Refused::missing("There is no picture of this file.");
    if held.size > thumbnail::LARGEST_FILE {
        return Err(none());
    }
    let made = thumbnail::make(copies, &held.file, &held.content.extension).map_err(|why| {
        if !matches!(why, thumbnail::Unmade::None) {
            super::serve::log(&why.to_string());
        }
        none()
    })?;
    Ok(record_file::response("image/png", "thumbnail", Some("png"), made))
}

/// The text of the record's `n`th `html` block, with its fence lines.
pub fn html(grove: &Tg, path: &str, n: usize) -> Result<String, Refused> {
    let none = || Refused::missing("There is no such HTML block.");
    let record = grove.get(path)?;
    let held = find(grove, &record)?;
    if TextKind::of(&held.content.media_type) != Some(TextKind::Markdown) || held.size > LONGEST_TEXT {
        return Err(none());
    }
    let bytes = fs::read(&held.file).map_err(record_file::FileError::Io)?;
    let text = TextKind::Markdown.text(&bytes);
    let block = blocks::nth_html(&text, n).ok_or_else(none)?;
    if block.len() > grove_local::fences::MAX_HTML_BYTES {
        return Err(Refused {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "too_large",
            message: "The HTML block holds more than 256 KB, and is shown as code.".to_owned(),
        });
    }
    Ok(block.to_owned())
}
