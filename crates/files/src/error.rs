use std::path::{Path, PathBuf};
use typed_graph_core::ApplyRefusal;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("no graph.toml in {} or above it", from.display())]
    NoGraph { from: PathBuf },
    #[error("{} is not valid TOML: {}", path.display(), source.message())]
    GraphToml {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("graph.toml has no `format`, or it isn't a string")]
    FormatMissing,
    #[error("graph format {found} is newer than this grove reads (0.x)")]
    FormatUnsupported { found: String },
    #[error("cannot read {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Why a write to the folder, or finishing an interrupted one, failed.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("cannot write {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot copy {}: {source}", path.display())]
    Copy {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the journal {} is not valid: {source}", path.display())]
    Journal {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

/// Names the path that couldn't be written.
pub(crate) fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> WriteError {
    let path = path.to_path_buf();
    move |source| WriteError::Io { path, source }
}

/// Why an `apply` didn't write.
#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error(transparent)]
    Read(#[from] ReadError),
    /// The edits were refused, and nothing was written.
    #[error(transparent)]
    Refused(#[from] ApplyRefusal),
    #[error(transparent)]
    Write(#[from] WriteError),
}
