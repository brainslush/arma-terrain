//! One open PBO.

use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

use arma_file_formats::real_virtuality::pbo::PboReader;

use super::window::Window;
use crate::error::guarded;
use crate::path::normal;
use crate::TerrainError;

/// The most a compressed file can grow: 2 bytes and a bit name up to 18.
const MAX_GROWTH: u64 = 9;

/// An open PBO with its table of files; no contents are kept.
pub struct Archive {
    path: PathBuf,
    reader: PboReader<Window<File>>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Archive")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, TerrainError> {
        let file = File::open(path).map_err(TerrainError::io(path))?;
        let reader = guarded(path.display(), || PboReader::from_stream(Window::new(file)))?;
        Ok(Self {
            path: path.to_owned(),
            reader,
        })
    }

    /// The path inside the game its files lie under.
    pub fn prefix(&self) -> Option<String> {
        self.reader
            .pbo
            .properties
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("prefix"))
            .map(|(_, v)| normal(v))
            .filter(|p| !p.is_empty())
    }

    /// The paths inside the game of the files whose name is `wanted`, sorted.
    pub fn paths(&self, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let prefix = self.prefix().unwrap_or_default();
        let names = self.reader.pbo.entries.keys().filter(|n| wanted(n));
        let mut paths: Vec<String> = names
            .map(|n| format!("{prefix}\\{}", n.replace('/', "\\")))
            .collect();
        paths.sort();
        paths
    }

    /// Whether it holds the file `name`, a lower case path below the prefix.
    pub fn has(&self, name: &str) -> bool {
        self.key(name).is_some()
    }

    /// The name as this PBO spells it: some use slashes.
    fn key(&self, name: &str) -> Option<String> {
        [name.to_owned(), name.replace('\\', "/")]
            .into_iter()
            .find(|k| self.reader.pbo.entries.contains_key(k))
    }

    /// The content of the file `name`, a lower case path below the prefix.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, TerrainError> {
        let Some(key) = self.key(name) else {
            return Ok(None);
        };
        let damaged = |why| {
            let what = format!("{name} in {}", self.path.display());
            Err(TerrainError::unreadable(what, why))
        };
        let entries = &self.reader.pbo.entries;
        let sizes = entries.get(&key).map(|e| (e.size(), e.stored_size()));
        let (size, stored) = sizes.unwrap_or_default();
        // The parser makes room for as many bytes as the table says.
        if u64::from(size) > u64::from(stored) * MAX_GROWTH {
            return damaged("its unpacked size is impossible");
        }
        // It also takes the prefix off a name that starts with it, once.
        let prefix = self.reader.get_prefix();
        let asked = if key.starts_with(&prefix) {
            format!("{prefix}{key}")
        } else {
            key.clone()
        };
        let found = guarded(self.path.display(), || self.reader.get_entry(&asked))?;
        if let Some(kept) = self.reader.pbo.entries.get_mut(&key) {
            kept.data = Vec::new();
        }
        match found {
            // When unpacking fails the parser hands out the packed content.
            Some(entry) if entry.data.len() as u64 != u64::from(size) => {
                damaged("it cannot be unpacked")
            }
            found => Ok(found.map(|e| e.data)),
        }
    }
}
