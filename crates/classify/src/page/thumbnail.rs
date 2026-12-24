//! The picture macOS makes of a file that a browser can't draw: a PDF, a 3D model, a document of an app.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// What stands in for the program that makes them, for tests only.
const PROGRAM_VARIABLE: &str = "GROVE_QLMANAGE";

/// How long one may take.
const WITHIN: Duration = Duration::from_secs(10);

/// The largest file one is made of.
pub const LARGEST_FILE: u64 = 256 << 20;

/// The largest picture that is taken.
const LARGEST: u64 = 16 << 20;

/// The longest side, in pixels.
const SIDE: &str = "1024";

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Why there is none, without the file's name.
#[derive(Debug, thiserror::Error)]
pub enum Unmade {
    /// The usual end for a kind of file that nothing on this Mac draws.
    #[error("there is no picture of this kind of file")]
    None,
    #[error("the file can't be copied for its picture, or the picture read: {0}")]
    Io(std::io::ErrorKind),
    #[error("the program that makes pictures of files can't be run: {0}")]
    Start(std::io::ErrorKind),
    #[error("a picture of a file took longer than {} seconds", WITHIN.as_secs())]
    Late,
}

/// The folder of the copies that pictures are made of. In the person's home, so that no other account can put one there.
pub fn folder_of_copies() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(".local/state/typed-graph/classify-pictures")
}

/// Deletes the folder with the copies that a server left there which was ended while it made pictures.
pub fn remove_copies(copies: &Path) -> io::Result<()> {
    match fs::remove_dir_all(copies) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Makes the folder anew, for the person alone.
pub fn empty_copies(copies: &Path) -> io::Result<()> {
    remove_copies(copies)?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(copies)
}

/// The thumbnail as a PNG. The file is copied to the folder `copies`, under a name of our own, and all of it is gone
/// afterwards: the program that draws then needs no access to the graph.
pub fn make(copies: &Path, file: &Path, extension: &str) -> Result<Vec<u8>, Unmade> {
    let failed = |error: std::io::Error| Unmade::Io(error.kind());
    let folder = tempfile::tempdir_in(copies).map_err(failed)?;
    let copy = folder.path().join(format!("file.{extension}"));
    fs::copy(file, &copy).map_err(failed)?;
    let made = folder.path().join("made");
    fs::create_dir(&made).map_err(failed)?;

    let program = std::env::var_os(PROGRAM_VARIABLE).unwrap_or_else(|| OsString::from("/usr/bin/qlmanage"));
    let mut child = Command::new(program)
        .args(["-t", "-s", SIDE, "-o"])
        .args([&made, &copy])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Unmade::Start(error.kind()))?;
    wait(&mut child)?;

    // It ends well also when it made none, and names the picture by the file.
    let picture = fs::read_dir(&made)
        .map_err(failed)?
        .flatten()
        .next()
        .ok_or(Unmade::None)?;
    if picture.metadata().map_err(failed)?.len() > LARGEST {
        return Err(Unmade::None);
    }
    let picture = fs::read(picture.path()).map_err(failed)?;
    if picture.starts_with(PNG) {
        Ok(picture)
    } else {
        Err(Unmade::None)
    }
}

/// Waits for the program to end, and ends it when it takes too long.
fn wait(child: &mut Child) -> Result<(), Unmade> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) if start.elapsed() < WITHIN => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Unmade::Late);
            }
        }
    }
}
