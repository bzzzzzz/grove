//! Documents that are an archive of XML, and spreadsheets.

use crate::{MOST_TEXT, markup};
use calamine::{Data, Reader, open_workbook_auto};
use quick_xml::events::Event;
use std::fmt::Write;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

/// Far more than a part of a document has, and a bound for an archive made to unpack without end.
const MOST_XML: u64 = 50_000_000;

/// The text of a Word document, a line for each paragraph, with its notes, headers and footers.
pub fn read_docx(file: &Path) -> Option<String> {
    let is_text = |name: &str| {
        name.strip_prefix("word/")
            .and_then(|name| name.strip_suffix(".xml"))
            .is_some_and(|name| {
                ["document", "footnotes", "endnotes", "comments"].contains(&name)
                    || name.starts_with("header")
                    || name.starts_with("footer")
            })
    };
    // The document itself before what is around it.
    let mut parts = read_parts(file, is_text)?;
    parts.sort_by_key(|(name, _)| name != "word/document.xml");
    Some(join(parts, |xml| read_paragraphs(xml, true)))
}

/// The slides in their order, each followed by its notes.
pub fn read_pptx(file: &Path) -> Option<String> {
    let number = |name: &str| -> Option<(u32, bool)> {
        let name = name.strip_suffix(".xml")?;
        let slide = name.strip_prefix("ppt/slides/slide").map(|at| (at, false));
        let (at, is_note) = slide.or_else(|| Some((name.strip_prefix("ppt/notesSlides/notesSlide")?, true)))?;
        Some((at.parse().ok()?, is_note))
    };
    let mut parts = read_parts(file, |name| number(name).is_some())?;
    parts.sort_by_key(|(name, _)| number(name));
    Some(join(parts, |xml| read_paragraphs(xml, true)))
}

pub fn read_open_document(file: &Path) -> Option<String> {
    let parts = read_parts(file, |name| name == "content.xml")?;
    Some(join(parts, |xml| read_paragraphs(xml, false)))
}

/// The pages of a book, in the order they are packed.
pub fn read_epub(file: &Path) -> Option<String> {
    let is_page = |name: &str| {
        let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase());
        extension.is_some_and(|extension| ["xhtml", "html", "htm"].contains(&extension.as_str()))
    };
    Some(join(read_parts(file, is_page)?, |page| Some(markup::strip(page))))
}

/// Every sheet's name and rows, a line for each row that holds something.
pub fn read_sheet(file: &Path) -> Option<String> {
    let mut book = open_workbook_auto(file).ok()?;
    let mut text = String::new();
    for name in book.sheet_names() {
        text.push_str(&name);
        text.push('\n');
        let Ok(cells) = book.worksheet_range(&name) else {
            continue;
        };
        for row in cells.rows() {
            let before = text.len();
            for cell in row {
                if text.len() > before && !matches!(cell, Data::Empty) {
                    text.push('\t');
                }
                push_cell(&mut text, cell);
            }
            if text.len() > before {
                text.push('\n');
            }
            if text.len() > MOST_TEXT {
                return Some(text);
            }
        }
    }
    Some(text)
}

fn push_cell(text: &mut String, cell: &Data) {
    // Writing to a string doesn't fail.
    let _ = match cell {
        Data::Empty => Ok(()),
        Data::DateTime(at) if at.is_datetime() => {
            let (year, month, day, ..) = at.to_ymd_hms_milli();
            write!(text, "{year:04}-{month:02}-{day:02}")
        }
        cell => write!(text, "{cell}"),
    };
}

/// The parts of the archive whose name fits, as text. `None` when it isn't an archive.
fn read_parts(file: &Path, fits: impl Fn(&str) -> bool) -> Option<Vec<(String, String)>> {
    let mut archive = ZipArchive::new(File::open(file).ok()?).ok()?;
    let mut parts = Vec::new();
    let mut size = 0;
    for at in 0..archive.len() {
        // A part that can't be read doesn't take the others with it.
        let Ok(part) = archive.by_index(at) else {
            continue;
        };
        let Ok(name) = part.name().map(std::borrow::Cow::into_owned) else {
            continue;
        };
        if !fits(&name) {
            continue;
        }
        let mut bytes = Vec::new();
        let _ = part.take(MOST_XML).read_to_end(&mut bytes);
        size += bytes.len() as u64;
        parts.push((name, String::from_utf8_lossy(&bytes).into_owned()));
        if size > MOST_XML {
            break;
        }
    }
    Some(parts)
}

fn join(parts: Vec<(String, String)>, read: impl Fn(&str) -> Option<String>) -> String {
    let texts: Vec<String> = parts.iter().filter_map(|(_, part)| read(part)).collect();
    texts.join("\n")
}

/// The text of an office document's XML, a line for each paragraph. In Microsoft's formats only what is in a `t` is
/// shown.
fn read_paragraphs(xml: &str, is_in_t: bool) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut text = String::new();
    let mut is_in_text = !is_in_t;
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) if is_in_t && tag.local_name().as_ref() == "t" => is_in_text = true,
            Event::End(tag) if is_in_t && tag.local_name().as_ref() == "t" => is_in_text = false,
            Event::End(tag) if ["p", "h"].contains(&tag.local_name().as_ref()) => text.push('\n'),
            Event::Empty(tag) if ["tab", "br", "s", "line-break"].contains(&tag.local_name().as_ref()) => {
                text.push(' ');
            }
            Event::Text(part) if is_in_text => text.push_str(&part.xml10_content()),
            Event::GeneralRef(entity) if is_in_text => {
                if let Some(named) = quick_xml::escape::resolve_predefined_entity(&entity) {
                    text.push_str(named);
                } else if let Ok(Some(character)) = entity.resolve_char_ref() {
                    text.push(character);
                }
            }
            Event::Eof => return Some(text),
            _ => {}
        }
    }
}
