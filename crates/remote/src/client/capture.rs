//! Packing a file or folder for the other computer, as `share` takes it in.

use crate::api::{CAPTURE_END, CAPTURE_ITEM, CAPTURE_REQUEST, Captured};
use std::io::{self, Write};
use std::path::Path;
use tar::{Builder, Header};

pub fn pack(out: impl Write, asked: &Captured, path: &Path) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "it has no name"))?;
    let mut tar = Builder::new(out);
    // The other end takes plain files only.
    tar.sparse(false);
    let said = serde_json::to_vec(asked)?;
    add(&mut tar, CAPTURE_REQUEST, &said)?;
    let item = Path::new(CAPTURE_ITEM).join(name);
    // A link given by the person stands for what it leads to. One in a folder stays a link.
    if std::fs::metadata(path)?.is_dir() {
        tar.follow_symlinks(false);
        tar.append_dir_all(item, path.canonicalize()?)?;
    } else {
        tar.append_path_with_name(path, item)?;
    }
    add(&mut tar, CAPTURE_END, &[])?;
    tar.into_inner()?.flush()
}

fn add(tar: &mut Builder<impl Write>, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut header = Header::new_gnu();
    header.set_mode(0o600);
    header.set_size(bytes.len() as u64);
    tar.append_data(&mut header, name, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share;
    use googletest::prelude::*;
    use grove_elsewhere::command::CaptureOptions;
    use std::os::unix::fs::symlink;

    #[gtest]
    fn what_is_packed_here_is_taken_there() {
        let folder = tempfile::tempdir().expect("a folder");
        let trip = folder.path().join("Trip");
        let long = "a".repeat(150);
        std::fs::create_dir_all(trip.join(&long)).expect("a folder");
        std::fs::write(trip.join(&long).join("é.txt"), "text").expect("written");
        symlink("/nowhere", trip.join("link")).expect("a link");
        symlink(&trip, folder.path().join("Also")).expect("a link");
        let asked = Captured {
            graph: "Life".to_owned(),
            options: CaptureOptions::default(),
        };

        for (path, name) in [("Trip", "Trip"), ("Also", "Also")] {
            let mut packed = Vec::new();
            pack(&mut packed, &asked, &folder.path().join(path)).expect("packed");
            let taken = share::take_capture(packed.as_slice()).expect("taken");

            expect_true!(taken.item.ends_with(name));
            expect_eq!(
                std::fs::read_to_string(taken.item.join(&long).join("é.txt")).expect("read"),
                "text"
            );
            expect_true!(taken.item.join("link").is_symlink());
        }
    }
}
