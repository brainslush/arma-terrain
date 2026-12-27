//! The game's files, found by their path inside the game.

mod archive;
mod window;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use archive::Archive;

use crate::{GamePath, TerrainError};

/// How deep PBOs are searched below a folder.
const MAX_DEPTH: u32 = 8;
/// How many PBOs stay open. An install has more than a process may open.
const MAX_OPEN: usize = 64;

/// A file that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The file on disk.
    pub file: PathBuf,
    /// Why it was left out.
    pub why: String,
}

/// One file of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameFile {
    /// Its content.
    pub bytes: Vec<u8>,
    /// The PBO it came from.
    pub pbo: PathBuf,
}

/// The files of an install: every PBO below some folders.
///
/// Its PBOs are read when they are needed; contents are not kept.
#[derive(Debug)]
pub struct GameFiles {
    /// Every readable PBO, in the order of the folders, then by path.
    pbos: Vec<PathBuf>,
    /// The PBOs of each prefix, as places in `pbos`.
    prefixes: HashMap<String, Vec<usize>>,
    skipped: Vec<Skipped>,
    /// The open PBOs, the one used last at the end.
    open: Mutex<Vec<(usize, Archive)>>,
}

impl GameFiles {
    /// Finds the PBOs below `folders`.
    ///
    /// When two PBOs hold the same file, the one below the folder listed later wins, so mods
    /// come after the game. PBOs that cannot be read or name no prefix are left out and listed
    /// in [`GameFiles::skipped`].
    ///
    /// # Errors
    ///
    /// [`TerrainError::Io`] when one of `folders` cannot be read.
    pub fn open(folders: &[PathBuf]) -> Result<Self, TerrainError> {
        let mut pbos = Vec::new();
        let mut skipped = Vec::new();
        for folder in folders {
            let mut found = Vec::new();
            fs::read_dir(folder).map_err(TerrainError::io(folder))?;
            find_pbos(folder, 0, &mut found, &mut skipped);
            found.sort();
            pbos.append(&mut found);
        }
        let mut files = Self {
            pbos: Vec::with_capacity(pbos.len()),
            prefixes: HashMap::new(),
            skipped,
            open: Mutex::default(),
        };
        for path in pbos {
            match Archive::open(&path).map(|a| a.prefix()) {
                Ok(Some(prefix)) => {
                    files
                        .prefixes
                        .entry(prefix)
                        .or_default()
                        .push(files.pbos.len());
                    files.pbos.push(path);
                }
                Ok(None) => files.skipped.push(Skipped {
                    file: path,
                    why: "it has no prefix".into(),
                }),
                Err(e) => files.skipped.push(Skipped {
                    file: path,
                    why: e.to_string(),
                }),
            }
        }
        Ok(files)
    }

    /// Reads one file of the game; `None` when no PBO holds it.
    ///
    /// # Errors
    ///
    /// [`TerrainError`] when the PBO that holds it cannot be read.
    pub fn read(&self, path: &GamePath) -> Result<Option<GameFile>, TerrainError> {
        let Some((pbo, name)) = self.find(path.as_str())? else {
            return Ok(None);
        };
        let bytes = self.with_pbo(pbo, |a| a.read(name))?;
        let pbo = self.pbos.get(pbo).cloned().unwrap_or_default();
        Ok(bytes.map(|bytes| GameFile { bytes, pbo }))
    }

    /// The PBO that holds the file `whole`, and the file's name in it.
    fn find<'a>(&self, whole: &'a str) -> Result<Option<(usize, &'a str)>, TerrainError> {
        // From the longest possible prefix down, at folder borders only.
        for (border, _) in whole.rmatch_indices('\\') {
            let (prefix, rest) = whole.split_at(border);
            let name = rest.trim_start_matches('\\');
            for &pbo in self.prefixes.get(prefix).into_iter().flatten().rev() {
                if self.with_pbo(pbo, |a| Ok(a.has(name)))? {
                    return Ok(Some((pbo, name)));
                }
            }
        }
        Ok(None)
    }

    /// The PBO that holds a file; `None` when none does. The file itself is not read.
    ///
    /// # Errors
    ///
    /// [`TerrainError`] when a PBO that may hold it cannot be read.
    pub fn holder(&self, path: &GamePath) -> Result<Option<&Path>, TerrainError> {
        let found = self.find(path.as_str())?;
        Ok(found.and_then(|(pbo, _)| self.pbos.get(pbo).map(PathBuf::as_path)))
    }

    /// The content of a file that has to be there.
    pub(crate) fn need(&self, path: &GamePath) -> Result<Vec<u8>, TerrainError> {
        let file = self.read(path)?;
        file.map(|f| f.bytes)
            .ok_or_else(|| TerrainError::Missing(path.clone()))
    }

    /// Reads every file whose name inside its PBO is `wanted`, PBO by PBO.
    ///
    /// `each` gets the PBO, the file's path in the game and the content. As in
    /// [`GameFiles::read`], a file that another PBO replaces does not count.
    pub(crate) fn visit(
        &self,
        wanted: impl Fn(&str) -> bool,
        mut each: impl FnMut(&Path, &str, Result<Vec<u8>, TerrainError>),
    ) {
        for (pbo, file) in self.pbos.iter().enumerate() {
            let paths = match self.with_pbo(pbo, |a| Ok(a.paths(&wanted))) {
                Ok(paths) => paths,
                Err(e) => {
                    each(file, "", Err(e));
                    continue;
                }
            };
            for path in paths {
                let content = match self.find(&path) {
                    Ok(Some((holder, name))) if holder == pbo => {
                        self.with_pbo(pbo, |a| a.read(name))
                    }
                    Ok(_) => Ok(None),
                    Err(e) => Err(e),
                };
                if let Some(content) = content.transpose() {
                    each(file, &path, content);
                }
            }
        }
    }

    /// Every PBO that can be read, in the order of the folders, then by path.
    #[must_use]
    pub fn pbos(&self) -> &[PathBuf] {
        &self.pbos
    }

    /// The PBOs and folders that were left out.
    #[must_use]
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// Runs `f` on an open PBO.
    fn with_pbo<T>(
        &self,
        pbo: usize,
        f: impl FnOnce(&mut Archive) -> Result<T, TerrainError>,
    ) -> Result<T, TerrainError> {
        // A thread that panicked while reading leaves the list itself whole.
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entry = if let Some(at) = open.iter().position(|(k, _)| *k == pbo) {
            open.remove(at)
        } else {
            let path = self.pbos.get(pbo).map(PathBuf::as_path);
            (pbo, Archive::open(path.unwrap_or(Path::new("")))?)
        };
        let result = f(&mut entry.1);
        if open.len() >= MAX_OPEN {
            open.remove(0);
        }
        open.push(entry);
        result
    }
}

/// Collects the PBOs below `folder`; folders that cannot be read go to `skipped`.
fn find_pbos(folder: &Path, depth: u32, found: &mut Vec<PathBuf>, skipped: &mut Vec<Skipped>) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => {
            skipped.push(Skipped {
                file: folder.to_owned(),
                why: e.to_string(),
            });
            return;
        }
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth < MAX_DEPTH {
                find_pbos(&path, depth + 1, found, skipped);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pbo"))
        {
            found.push(path);
        }
    }
}
