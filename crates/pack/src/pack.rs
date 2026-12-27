//! A map pack's folder, read as it is.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::Digest as _;

use crate::error::PackError;
use crate::id::{is_extension, Checksum, Digest, PartKey, SourceName};
use crate::index::{PackIndex, PartEntry, Terrain, INDEX_FILE};

/// The name under which a new index is written before it takes its place.
const INDEX_TEMPORARY: &str = ".index.json.tmp";

impl Terrain {
    /// The folder of this terrain's pack in the folder `packs`.
    #[must_use]
    pub fn folder(&self, packs: &Path) -> PathBuf {
        packs
            .join(self.name().as_str())
            .join(self.version().to_string())
    }
}

/// A map pack opened as it is, without looking at the game's files.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub(crate) dir: PathBuf,
    pub(crate) index: PackIndex,
}

impl Pack {
    /// Opens the pack in the folder `dir`.
    ///
    /// # Errors
    ///
    /// [`PackError::Io`] without a readable index, [`PackError::UnknownFormat`] or
    /// [`PackError::Invalid`] for an index this version cannot use.
    pub fn open(dir: &Path) -> Result<Self, PackError> {
        let path = dir.join(INDEX_FILE);
        let bytes = fs::read(&path).map_err(PackError::io(&path))?;
        Ok(Self {
            dir: dir.to_owned(),
            index: PackIndex::parse(&bytes).map_err(|e| match e {
                PackError::Invalid { what, why } => {
                    PackError::invalid(format!("{}: {what}", dir.display()), why)
                }
                other => other,
            })?,
        })
    }

    /// The pack's index.
    #[must_use]
    pub const fn index(&self) -> &PackIndex {
        &self.index
    }

    /// The path of a part's file.
    ///
    /// # Errors
    ///
    /// [`PackError::Missing`] when the part is not listed, its file is not there in the listed size,
    /// or a part it was made from has changed since.
    pub fn part(&self, key: &PartKey) -> Result<PathBuf, PackError> {
        if self.usable(key, None) {
            let entry = self.index.part(key);
            entry.map(|e| self.dir.join(e.file()))
        } else {
            None
        }
        .ok_or_else(|| PackError::Missing(key.clone()))
    }

    /// Whether a part can be used, with `installed` also against the installed game files.
    pub(crate) fn usable(
        &self,
        key: &PartKey,
        installed: Option<&BTreeMap<SourceName, Checksum>>,
    ) -> bool {
        self.index.part(key).is_some_and(|entry| {
            fs::metadata(self.dir.join(entry.file()))
                .is_ok_and(|m| m.is_file() && m.len() == entry.bytes())
        }) && !self.outdated(key, installed)
    }

    /// Whether a listed part, or one it was made from, was made from something that has changed.
    fn outdated(&self, key: &PartKey, installed: Option<&BTreeMap<SourceName, Checksum>>) -> bool {
        self.origins([key]).iter().any(|entry| {
            let source_changed = installed.is_some_and(|now| {
                let mut sources = entry.sources().iter();
                sources.any(|(name, sum)| now.get(name) != Some(sum))
            });
            source_changed
                || entry.made_from().iter().any(|(input, digest)| {
                    let listed = self.index.part(input);
                    listed.is_some_and(|l| l.sha256() != *digest)
                })
        })
    }

    /// The listed parts among `keys` and everything they were made from, each once.
    ///
    /// An index from elsewhere may name parts in a circle or in a very long chain.
    pub(crate) fn origins<'a>(
        &'a self,
        keys: impl IntoIterator<Item = &'a PartKey>,
    ) -> Vec<&'a PartEntry> {
        let mut waiting: Vec<&PartKey> = keys.into_iter().collect();
        let mut seen = BTreeSet::new();
        let mut found = Vec::new();
        while let Some(key) = waiting.pop() {
            if let Some(entry) = self.index.part(key).filter(|_| seen.insert(key)) {
                waiting.extend(entry.made_from().iter().map(|(input, _)| input));
                found.push(entry);
            }
        }
        found
    }
}

/// Copies the named parts of a pack into the folder `to`, which becomes a pack of its own.
///
/// Only what is named is copied: a part of another tool leaves its host only when the caller says
/// so. The index is written last, so a copy that broke off is no pack and can be repeated.
///
/// # Errors
///
/// [`PackError::Missing`] when a named part is not usable, [`PackError::Invalid`] when `to` is a
/// pack or holds other files, [`PackError::Io`] when a file cannot be copied.
pub fn copy(from: &Pack, to: &Path, parts: &[PartKey]) -> Result<Pack, PackError> {
    let paths = parts
        .iter()
        .map(|key| from.part(key))
        .collect::<Result<Vec<_>, _>>()?;
    fs::create_dir_all(to).map_err(PackError::io(to))?;
    for held in fs::read_dir(to).map_err(PackError::io(to))? {
        let name = held.map_err(PackError::io(to))?.file_name();
        if !name
            .to_str()
            .is_some_and(|n| n == INDEX_TEMPORARY || part_of(n).is_some())
        {
            let what = to.display().to_string();
            let why = format!("holds {}, a copy needs a new folder", name.display());
            return Err(PackError::invalid(what, why));
        }
    }
    let mut index = from.index.without_parts();
    for (key, path) in parts.iter().zip(paths) {
        if let Some(entry) = from.index.part(key) {
            let target = to.join(entry.file());
            let mut source = File::open(&path).map_err(PackError::io(&path))?;
            File::create(&target)
                .and_then(|mut f| io::copy(&mut source, &mut f).and_then(|_| f.sync_all()))
                .map_err(PackError::io(&target))?;
            index.insert(entry.clone());
        }
    }
    write_index(to, &index)?;
    Ok(Pack {
        dir: to.to_owned(),
        index,
    })
}

/// Compares every listed file with its size and digest, as after a transfer.
///
/// # Errors
///
/// [`PackError::Invalid`] naming the first file that differs, [`PackError::Io`] when one cannot be
/// read.
pub fn verify(pack: &Pack) -> Result<(), PackError> {
    for entry in pack.index.parts() {
        let path = pack.dir.join(entry.file());
        let size = fs::metadata(&path).map_err(PackError::io(&path))?.len();
        if size != entry.bytes() || digest(&path)? != entry.sha256() {
            let what = path.display().to_string();
            return Err(PackError::invalid(what, "not the content the index lists"));
        }
    }
    Ok(())
}

/// The digest of a file's content.
pub(crate) fn digest(path: &Path) -> Result<Digest, PackError> {
    let mut file = File::open(path).map_err(PackError::io(path))?;
    let mut hash = sha2::Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match file.read(&mut buffer).map_err(PackError::io(path))? {
            0 => return Ok(Digest::new(hash.finalize().into())),
            n => hash.update(&buffer[..n]),
        }
    }
}

/// Puts `index` in place of the folder's index in one step.
pub(crate) fn write_index(dir: &Path, index: &PackIndex) -> Result<(), PackError> {
    let temporary = dir.join(INDEX_TEMPORARY);
    let path = dir.join(INDEX_FILE);
    File::create(&temporary)
        .and_then(|mut f| f.write_all(&index.to_bytes()).and_then(|()| f.sync_all()))
        .map_err(PackError::io(&temporary))?;
    fs::rename(&temporary, &path).map_err(PackError::io(&path))
}

/// The part a file belongs to by its name, `<part>.<12 hex digits>.<extension>`.
pub(crate) fn part_of(file: &str) -> Option<PartKey> {
    let (rest, extension) = file.rsplit_once('.')?;
    let (name, hash) = rest.rsplit_once('.')?;
    let is_hash = hash.len() == 12 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (is_hash && is_extension(extension))
        .then(|| PartKey::new(name, 0).ok())
        .flatten()
}
