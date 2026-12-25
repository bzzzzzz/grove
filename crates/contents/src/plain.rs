//! Files that are text, and mail.

use mail_parser::MessageParser;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// A longer file is a program's data, and not something a person reads.
const LONGEST: u64 = 16_000_000;
/// What is looked at to tell a text.
const HEAD: usize = 8192;

/// The file as text, in UTF-8 or UTF-16.
pub fn read(file: &Path) -> Option<String> {
    let size = fs::metadata(file).ok()?.len();
    if size > LONGEST {
        return None;
    }
    let mut bytes = Vec::new();
    let mut file = File::open(file).ok()?;
    file.by_ref().take(HEAD as u64).read_to_end(&mut bytes).ok()?;
    let is_wide = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    // Most of what isn't text shows at once, and isn't read on.
    if !is_wide && bytes.contains(&0) {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    if is_wide {
        return Some(read_wide(&bytes));
    }
    let text = String::from_utf8(bytes).ok()?;
    (!text.contains('\0')).then_some(text)
}

fn read_wide(bytes: &[u8]) -> String {
    let is_little = bytes[0] == 0xFF;
    let units = bytes[2..].as_chunks::<2>().0.iter().map(|pair| {
        if is_little {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

/// A flight's log without the positions, one a second.
pub fn read_flight(log: &str) -> String {
    let lines = log.lines().filter(|line| !line.starts_with('B'));
    lines.flat_map(|line| [line, "\n"]).collect()
}

/// Who wrote it to whom, about what, and what it says, with the names of what is attached.
pub fn read_mail(bytes: &[u8]) -> Option<String> {
    let mail = MessageParser::default().parse(bytes)?;
    let mut lines = Vec::new();
    lines.extend(mail.subject().map(str::to_owned));
    for people in [mail.from(), mail.to(), mail.cc()].into_iter().flatten() {
        for person in people.iter() {
            let parts = [person.name(), person.address()];
            lines.push(parts.into_iter().flatten().collect::<Vec<_>>().join(" "));
        }
    }
    lines.extend((0..mail.text_body_count()).filter_map(|at| Some(mail.body_text(at)?.into_owned())));
    lines.extend(mail.attachments().filter_map(|part| {
        use mail_parser::MimeHeaders;
        part.attachment_name().map(str::to_owned)
    }));
    Some(lines.join("\n"))
}
