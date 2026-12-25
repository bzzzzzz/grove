//! The text that is in a file: a document's, a spreadsheet's, a book's, a mail's, or the file's own.
//!
//! The readers are given any file a person keeps, so whoever calls this for files that weren't looked at does it in a
//! process of its own: a broken file may crash a reader, or keep it busy for good.

#![forbid(unsafe_code)]

mod markup;
mod office;
mod pdf;
mod plain;

pub use office::read_docx;

use std::fs;
use std::path::Path;
use std::process::Command;

/// How much text is kept of one file, in bytes: more than a long book has.
pub const MOST_TEXT: usize = 8_000_000;

/// How the text of a file is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Pdf,
    Docx,
    Pptx,
    Sheet,
    OpenDocument,
    Epub,
    Mail,
    Html,
    /// What only macOS's own converter reads: the old Word format and RTF.
    Converted,
    /// A flight's log, whose text is what isn't positions.
    Flight,
    /// Anything else, which has a text when it is one.
    Plain,
}

/// What holds no words: pictures, sound, video, archives, programs, fonts, and shapes, which are numbers even when they
/// are written as text.
const WORDLESS: &[&str] = &[
    "3ds", "3mf", "7z", "aac", "aif", "aiff", "amf", "app", "avi", "avif", "bin", "blend", "bmp", "bz2", "db", "dmg",
    "dwg", "dxf", "exe", "f3d", "flac", "gcode", "gif", "gz", "heic", "heif", "ico", "iso", "jpeg", "jpg", "m4a",
    "m4v", "mkv", "mov", "mp3", "mp4", "obj", "ogg", "otf", "pkg", "ply", "png", "psd", "rar", "raw", "sqlite", "step",
    "stl", "stp", "tar", "tgz", "tif", "tiff", "ttf", "wav", "webm", "webp", "woff", "woff2", "xz", "zip",
];

impl Kind {
    /// How a file with this extension is read, or `None` when it holds no words.
    pub fn of(extension: &str) -> Option<Kind> {
        let extension = extension.to_lowercase();
        Some(match extension.as_str() {
            "pdf" => Kind::Pdf,
            "docx" | "docm" | "dotx" => Kind::Docx,
            "pptx" | "pptm" | "ppsx" => Kind::Pptx,
            "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => Kind::Sheet,
            "odt" | "odp" | "ott" => Kind::OpenDocument,
            "epub" => Kind::Epub,
            "eml" => Kind::Mail,
            "html" | "htm" | "xhtml" => Kind::Html,
            "doc" | "rtf" => Kind::Converted,
            "igc" => Kind::Flight,
            other if WORDLESS.contains(&other) => return None,
            _ => Kind::Plain,
        })
    }

    /// A short name, for a file's.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Pdf => "pdf",
            Kind::Docx => "docx",
            Kind::Pptx => "pptx",
            Kind::Sheet => "sheet",
            Kind::OpenDocument => "odf",
            Kind::Epub => "epub",
            Kind::Mail => "mail",
            Kind::Html => "html",
            Kind::Converted => "converted",
            Kind::Flight => "flight",
            Kind::Plain => "plain",
        }
    }
}

/// The text of the file, or `None` when it has none that can be read.
pub fn read(file: &Path, kind: Kind) -> Option<String> {
    let mut text = match kind {
        Kind::Pdf => pdf::read(fs::read(file).ok()?)?,
        Kind::Docx => office::read_docx(file)?,
        Kind::Pptx => office::read_pptx(file)?,
        Kind::Sheet => office::read_sheet(file)?,
        Kind::OpenDocument => office::read_open_document(file)?,
        Kind::Epub => office::read_epub(file)?,
        Kind::Mail => plain::read_mail(&fs::read(file).ok()?)?,
        Kind::Html => markup::strip(&plain::read(file)?),
        Kind::Converted => convert(file)?,
        Kind::Flight => plain::read_flight(&plain::read(file)?),
        Kind::Plain => plain::read(file)?,
    };
    cut(&mut text, MOST_TEXT);
    (!text.trim().is_empty()).then_some(text)
}

/// Cuts the text to so many bytes, between two characters.
fn cut(text: &mut String, most: usize) {
    text.truncate(text.floor_char_boundary(most));
}

/// By the converter that comes with macOS. Elsewhere it can't be read.
fn convert(file: &Path) -> Option<String> {
    let output = Command::new("/usr/bin/textutil")
        .args(["-convert", "txt", "-encoding", "UTF-8", "-stdout"])
        .arg(file)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}
