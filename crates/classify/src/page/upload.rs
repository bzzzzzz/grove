//! A file dropped on the page, on its way to the inbox.

use super::serve::log;
use crate::Failure;
use crate::graph::{Record, Tg};
use axum::body::{Body, HttpBody};
use axum::http::{HeaderMap, StatusCode};
use grove_local::answer::Refused;
use percent_encoding::percent_decode_str;
use std::fs::File;
use std::future::poll_fn;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use tempfile::TempDir;

/// The largest file that is taken.
const LARGEST: usize = 256 << 20;

/// The file's name and the person's note on it, each percent-encoded, as a header holds only plain letters.
const NAME: &str = "grove-name";
const NOTE: &str = "grove-note";

/// A file that has arrived, in a folder of its own that goes with this.
pub struct Received {
    _folder: TempDir,
    file: PathBuf,
    note: Option<String>,
}

/// Takes the body in as a file of the name the headers give.
pub async fn receive(headers: &HeaderMap, body: Body) -> Result<Received, Refused> {
    let name = read_header(headers, NAME)?.unwrap_or_default();
    // Only a name: nothing of it may lead out of the folder.
    let mut parts = Path::new(&name).components();
    if !matches!((parts.next(), parts.next()), (Some(Component::Normal(part)), None) if part == name.as_str()) {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "The file has no name that can be used.",
        ));
    }
    let too_large = || refused(StatusCode::PAYLOAD_TOO_LARGE, "A file can have up to 256 MB.");
    if body.size_hint().lower() > LARGEST as u64 {
        return Err(too_large());
    }
    let folder = tempfile::tempdir().map_err(|error| unwritten(&error))?;
    let path = folder.path().join(&name);
    let mut file = File::create(&path).map_err(|error| unwritten(&error))?;
    let mut size = 0;
    let mut body = body;
    while let Some(frame) = poll_fn(|context| Pin::new(&mut body).poll_frame(context)).await {
        let frame = frame.map_err(|_| refused(StatusCode::BAD_REQUEST, "The file didn't arrive whole."))?;
        let Ok(data) = frame.into_data() else {
            continue;
        };
        size += data.len();
        if size > LARGEST {
            return Err(too_large());
        }
        file.write_all(&data).map_err(|error| unwritten(&error))?;
    }
    Ok(Received {
        _folder: folder,
        file: path,
        note: read_header(headers, NOTE)?.filter(|note| !note.trim().is_empty()),
    })
}

impl Received {
    /// Puts a copy in the graph's inbox.
    pub fn capture(&self, grove: &Tg) -> Result<Record, Failure> {
        grove.capture(&[self.file.as_os_str()], self.note.as_deref())
    }
}

fn read_header(headers: &HeaderMap, name: &str) -> Result<Option<String>, Refused> {
    let Some(value) = headers.get(name) else {
        return Ok(None);
    };
    let text = value
        .to_str()
        .ok()
        .and_then(|value| percent_decode_str(value).decode_utf8().ok());
    let text = text.ok_or_else(|| refused(StatusCode::BAD_REQUEST, "The file's name or note can't be read."))?;
    Ok(Some(text.into_owned()))
}

fn refused(status: StatusCode, why: &str) -> Refused {
    Refused::new(status, "refused", why)
}

fn unwritten(error: &io::Error) -> Refused {
    log(&format!("a dropped file can't be written: {}", error.kind()));
    refused(
        StatusCode::INTERNAL_SERVER_ERROR,
        "The file can't be kept on the computer.",
    )
}
