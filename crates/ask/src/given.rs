//! The files an agent is given: copies, in a folder of their own that goes when this does.

use crate::{Failure, io_error};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use tempfile::TempDir;
use typed_graph_files::{Layout, beside};

pub struct Given {
    folder: TempDir,
    /// Their paths in the folder, sorted.
    files: Vec<String>,
}

impl Given {
    /// The text, as the file `sample.txt`.
    pub fn sample(text: &str) -> Result<Given, Failure> {
        let mut given = Given::new()?;
        let file = given.folder().join("sample.txt");
        fs::write(&file, text).map_err(io_error(&file))?;
        given.files.push("sample.txt".to_owned());
        Ok(given)
    }

    /// The record at `idx` of a graph: its file, or its folder with all the graph reads of it. That leaves out what the
    /// graph's settings ignore, and symlinks, which may lead anywhere.
    pub fn record(layout: &[Layout], idx: usize) -> Result<Given, Failure> {
        let mut given = Given::new()?;
        let name = Path::new(layout[idx].path.file_name().unwrap_or_default());
        if layout[idx].is_folder {
            given.copy_folder(layout, idx, name)?;
        } else {
            given.copy_file(&layout[idx].path, name)?;
        }
        given.files.sort();
        Ok(given)
    }

    pub(crate) fn folder(&self) -> &Path {
        self.folder.path()
    }

    pub(crate) fn files(&self) -> &[String] {
        &self.files
    }

    fn new() -> Result<Given, Failure> {
        Ok(Given {
            folder: tempfile::tempdir().map_err(io_error(&std::env::temp_dir()))?,
            files: Vec::new(),
        })
    }

    /// `to` is the path in the folder copied to.
    fn copy_folder(&mut self, layout: &[Layout], idx: usize, to: &Path) -> Result<(), Failure> {
        let target = self.folder().join(to);
        fs::create_dir(&target).map_err(io_error(&target))?;
        if let Some(index) = &layout[idx].blob_file {
            self.copy_with_metadata(index, to)?;
        }
        for (child, place) in layout.iter().enumerate() {
            if place.home != Some(idx) {
                continue;
            }
            if place.is_folder {
                self.copy_folder(layout, child, &to.join(place.path.file_name().unwrap_or_default()))?;
            } else {
                self.copy_with_metadata(&place.path, to)?;
            }
        }
        Ok(())
    }

    /// Copies a file into the folder `to`, and the metadata beside it if there is any.
    fn copy_with_metadata(&mut self, file: &Path, to: &Path) -> Result<(), Failure> {
        let metadata = beside(file);
        for file in [file, &metadata] {
            // Not a symlink of that name.
            if file.symlink_metadata().is_ok_and(|found| found.is_file()) {
                self.copy_file(file, &to.join(file.file_name().unwrap_or_default()))?;
            }
        }
        Ok(())
    }

    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<(), Failure> {
        let target = self.folder().join(to);
        // Not `fs::copy`: on macOS it makes a clone, which shows as a change to the file, and the service would run again.
        let mut source = File::open(from).map_err(io_error(from))?;
        let mut copy = File::create(&target).map_err(io_error(&target))?;
        io::copy(&mut source, &mut copy).map_err(io_error(from))?;
        self.files.push(to.to_string_lossy().into_owned());
        Ok(())
    }
}
