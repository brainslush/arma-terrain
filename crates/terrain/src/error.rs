//! What can go wrong while reading the game.

use std::error::Error;
use std::fmt::Display;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use arma_file_formats::errors::AffError;

use crate::GamePath;

/// An expected failure of reading the game's files.
#[derive(Debug, thiserror::Error)]
pub enum TerrainError {
    /// The file system refused.
    #[error("{}: {source}", path.display())]
    Io {
        /// The file or folder concerned.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// Something is not what its format says it should be.
    #[error("{what}: {why}")]
    Unreadable {
        /// The file or value.
        what: String,
        /// What is wrong with it.
        why: String,
    },
    /// The game's config does not know this world, or not its file.
    #[error("the game's config has no world {0} with a world file")]
    NoWorld(String),
    /// No installed PBO holds this file.
    #[error("no installed PBO holds {0}")]
    Missing(GamePath),
}

impl TerrainError {
    /// Turns an I/O error on `path` into a [`TerrainError::Io`].
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    pub(crate) fn unreadable(what: impl Display, why: impl Display) -> Self {
        Self::Unreadable {
            what: what.to_string(),
            why: why.to_string(),
        }
    }
}

/// Runs a parser of `arma-file-formats`, which may panic on damaged files, and turns both its
/// errors and its panics into [`TerrainError::Unreadable`].
pub(crate) fn guarded<T, E: Error + 'static>(
    what: impl Display,
    parse: impl FnOnce() -> Result<T, E>,
) -> Result<T, TerrainError> {
    panic::catch_unwind(AssertUnwindSafe(parse))
        .map_err(|_| TerrainError::unreadable(&what, "the parser gave up on it"))?
        .map_err(|e| {
            let error: &dyn Error = &e;
            let why = match error.downcast_ref() {
                // Its own text is a report over many lines, with places in the source code.
                Some(AffError::BinrwError(e)) => e.root_cause().to_string(),
                // The outer error often only says which kind it is.
                _ => error.source().unwrap_or(error).to_string(),
            };
            TerrainError::unreadable(&what, why.lines().next().unwrap_or_default())
        })
}
