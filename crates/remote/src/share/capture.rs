//! Taking a capture in: a tar with what is said of it, the file or folder, and the end.

use crate::api::{CAPTURE_END, CAPTURE_ITEM, CAPTURE_REQUEST, Captured};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use tar::EntryType;
use tempfile::TempDir;

/// The longest that is said of a capture.
const LONGEST_REQUEST: u64 = 1 << 20;

/// A capture that has come whole. Its folder is deleted with it.
pub struct Taken {
    pub asked: Captured,
    pub item: PathBuf,
    _folder: TempDir,
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Unpacks the stream in a folder of its own. Nothing is written outside it, and nothing is taken that isn't a file, a
/// folder or a link within the folder that is captured.
pub fn take(stream: impl Read) -> io::Result<Taken> {
    let folder = tempfile::Builder::new().prefix("grove-share-").tempdir()?;
    let mut archive = tar::Archive::new(stream);
    let mut entries = archive.entries()?;
    let mut first = entries.next().ok_or_else(|| invalid("it is empty"))??;
    if first.path()? != Path::new(CAPTURE_REQUEST) || first.size() > LONGEST_REQUEST {
        return Err(invalid("it doesn't start with what it is"));
    }
    let mut said = Vec::new();
    first.read_to_end(&mut said)?;
    let asked: Captured = serde_json::from_slice(&said).map_err(|_| invalid("what is said of it can't be read"))?;

    let mut name = None;
    let mut has_ended = false;
    for entry in entries {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if has_ended {
            return Err(invalid("something comes after its end"));
        }
        if path == Path::new(CAPTURE_END) {
            has_ended = true;
            continue;
        }
        let mut parts = path.components();
        let (Some(Component::Normal(top)), Some(Component::Normal(own))) = (parts.next(), parts.next()) else {
            return Err(invalid("a file is out of place"));
        };
        if top != CAPTURE_ITEM || name.get_or_insert_with(|| own.to_owned()) != own {
            return Err(invalid("a file is out of place"));
        }
        let is_inside = parts.next().is_some();
        match entry.header().entry_type() {
            EntryType::Regular | EntryType::Directory => {}
            // The capture itself may not be one: grove would follow it to a file of this computer.
            EntryType::Symlink if is_inside => {}
            _ => {
                return Err(invalid(
                    "it holds something that is no file, folder or link in a folder",
                ));
            }
        }
        if !entry.unpack_in(folder.path())? {
            return Err(invalid("a file is out of place"));
        }
    }
    if !has_ended {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "it was cut off"));
    }
    let name = name.ok_or_else(|| invalid("there is no file in it"))?;
    Ok(Taken {
        asked,
        item: folder.path().join(CAPTURE_ITEM).join(name),
        _folder: folder,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use tar::{Builder, Header};

    enum Part {
        File(&'static str, &'static str),
        Link(&'static str, &'static str),
        Hard(&'static str, &'static str),
    }

    const SAID: Part = Part::File(CAPTURE_REQUEST, r#"{"graph": "Life", "options": {"note": "n"}}"#);
    const END: Part = Part::File(CAPTURE_END, "");

    fn packed(parts: &[Part]) -> Vec<u8> {
        let mut tar = Builder::new(Vec::new());
        for part in parts {
            let mut header = Header::new_gnu();
            header.set_mode(0o644);
            let (path, link, text) = match part {
                Part::File(path, text) => (path, None, *text),
                Part::Link(path, to) => (path, Some((EntryType::Symlink, to)), ""),
                Part::Hard(path, to) => (path, Some((EntryType::Link, to)), ""),
            };
            header.set_size(text.len() as u64);
            if let Some((kind, to)) = link {
                header.set_entry_type(kind);
                header.set_link_name(to).expect("a link");
            }
            // Written as it is, since the crate refuses to write some of these.
            header.as_gnu_mut().expect("gnu").name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            tar.append(&header, text.as_bytes()).expect("packed");
        }
        tar.into_inner().expect("packed")
    }

    #[gtest]
    fn a_folder_comes_with_its_links_and_is_deleted_after() {
        let tar = packed(&[
            SAID,
            Part::File("item/Trip/a.txt", "a"),
            Part::Link("item/Trip/b", "a.txt"),
            END,
        ]);

        let taken = take(tar.as_slice()).expect("taken");

        expect_eq!(
            (taken.asked.graph.as_str(), taken.asked.options.note.as_deref()),
            ("Life", Some("n"))
        );
        expect_eq!(std::fs::read_to_string(taken.item.join("b")).expect("a file"), "a");
        let item = taken.item.clone();
        drop(taken);
        expect_false!(item.exists());
    }

    #[gtest]
    fn nothing_leads_out_of_its_folder_and_nothing_is_taken_in_part() {
        let evil: [&[Part]; 9] = [
            &[SAID, Part::File("item/../../x", "x"), END],
            &[SAID, Part::File("/etc/x", "x"), END],
            &[SAID, Part::Link("item/passwd", "/etc/passwd"), END],
            &[SAID, Part::Hard("item/passwd", "/etc/passwd"), END],
            &[SAID, Part::Hard("item/a/passwd", "/etc/passwd"), END],
            &[
                SAID,
                Part::Link("item/a/out", "/tmp"),
                Part::File("item/a/out/grove-evil", "x"),
                END,
            ],
            &[SAID, Part::File("item/a", "a"), Part::File("item/b", "b"), END],
            &[SAID, Part::File("item/a", "a")],
            &[SAID, END],
        ];
        for (index, parts) in evil.iter().enumerate() {
            expect_true!(take(packed(parts).as_slice()).is_err(), "{index}");
        }
        expect_false!(Path::new("/tmp/grove-evil").exists());
        expect_true!(take(packed(&[END]).as_slice()).is_err());
    }
}
