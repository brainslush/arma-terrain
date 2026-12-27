//! What can go wrong with a map pack.

use std::io;
use std::path::{Path, PathBuf};

use crate::id::{Checksum, PartKey};

/// An expected failure of reading or writing a map pack.
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    /// The file system refused.
    #[error("{}: {source}", path.display())]
    Io {
        /// The file or folder concerned.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// Something read or given breaks a rule of the format.
    #[error("{what}: {why}")]
    Invalid {
        /// What is wrong: a file, a name, a value.
        what: String,
        /// The rule it breaks.
        why: String,
    },
    /// The pack was written in a format this version does not know.
    #[error("map pack format {0} is not known")]
    UnknownFormat(u32),
    /// The folder holds another version of the terrain than the installed one.
    #[error("the folder holds terrain version {folder}, installed is {installed}")]
    OtherTerrain {
        /// The version the folder's index names.
        folder: Checksum,
        /// The version of the installed terrain.
        installed: Checksum,
    },
    /// The pack has no usable part of this name and version.
    #[error("no usable part {0}")]
    Missing(PartKey),
    /// A row of a part breaks a rule of the format.
    #[error("{part}, row {row}: {why}")]
    BadRow {
        /// The part's name.
        part: &'static str,
        /// The row, counted from 0.
        row: usize,
        /// The rule it breaks.
        why: String,
    },
}

impl PackError {
    /// Turns an I/O error on `path` into a [`PackError::Io`].
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    pub(crate) fn invalid(what: impl Into<String>, why: impl Into<String>) -> Self {
        Self::Invalid {
            what: what.into(),
            why: why.into(),
        }
    }
}
