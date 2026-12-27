//! Adding parts to a map pack.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::error::PackError;
use crate::id::{Checksum, Digest, PartKey, SourceName};
use crate::index::{Gap, Inputs, PackIndex, PartEntry, Terrain};
use crate::pack::{digest, part_of, write_index, Pack};

/// The name of the lock file in a pack's folder.
const LOCK_FILE: &str = ".lock";

/// How long a file is kept after it left the index, for readers that still need it.
const KEEP_LEFTOVERS: Duration = Duration::from_hours(24);

/// What a part is made from.
#[derive(Debug, Clone, Copy, Default)]
pub struct Origin<'a> {
    /// The game files used, by the names of their PBOs.
    pub sources: &'a [SourceName],
    /// The parts of the pack used.
    pub made_from: &'a [PartKey],
    /// The game files that would be needed but cannot be used.
    pub gaps: &'a [Gap],
    /// All that was looked up, for a tool that compares more than whole PBOs.
    pub inputs: Option<&'a Inputs>,
}

/// A map pack opened to be extended, by one tool at a time.
///
/// The folder stays locked until this is dropped. The system also frees the lock when the process
/// ends, so a crashed tool blocks nobody.
#[derive(Debug)]
pub struct Extender {
    pack: Pack,
    installed: BTreeMap<SourceName, Checksum>,
    tool: String,
    _lock: File,
}

impl Extender {
    /// Opens the pack of the installed `terrain` in the folder `packs`, or starts one.
    ///
    /// `installed` names the game files a part may be made from, with their present checksums.
    /// Waits while another tool extends the pack.
    ///
    /// # Errors
    ///
    /// [`PackError::OtherTerrain`] when the folder holds another version of the terrain, the errors
    /// of [`Pack::open`], and [`PackError::Io`].
    pub fn open(
        packs: &Path,
        terrain: &Terrain,
        installed: BTreeMap<SourceName, Checksum>,
        tool: &str,
    ) -> Result<Self, PackError> {
        let dir = terrain.folder(packs);
        fs::create_dir_all(&dir).map_err(PackError::io(&dir))?;
        let lock_path = dir.join(LOCK_FILE);
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(PackError::io(&lock_path))?;
        lock.lock().map_err(PackError::io(&lock_path))?;

        let pack = match Pack::open(&dir) {
            Err(PackError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                let index = PackIndex::new(terrain.clone());
                write_index(&dir, &index)?;
                Pack { dir, index }
            }
            opened => opened?,
        };
        let held = pack.index.terrain();
        if held.version() != terrain.version() || held.name() != terrain.name() {
            return Err(PackError::OtherTerrain {
                folder: held.version(),
                installed: terrain.version(),
            });
        }
        Ok(Self {
            pack,
            installed,
            tool: tool.to_owned(),
            _lock: lock,
        })
    }

    /// The pack with what was added so far, as a reader without the game files sees it.
    #[must_use]
    pub const fn pack(&self) -> &Pack {
        &self.pack
    }

    /// Whether a part is there and still fits the installed game files. If not, build it.
    #[must_use]
    pub fn usable(&self, key: &PartKey) -> bool {
        self.pack.usable(key, Some(&self.installed))
    }

    /// The path of a part's file.
    ///
    /// # Errors
    ///
    /// [`PackError::Missing`] when the part is not [usable](Self::usable).
    pub fn part(&self, key: &PartKey) -> Result<PathBuf, PackError> {
        if self.usable(key) {
            self.pack.part(key)
        } else {
            Err(PackError::Missing(key.clone()))
        }
    }

    /// Adds a part, in place of one with the same name and version.
    ///
    /// `origin` says what `write` uses. When this fails, the pack stays as it was.
    ///
    /// # Errors
    ///
    /// [`PackError::Missing`] when a part it is made from is not usable, [`PackError::Invalid`] when a
    /// source is not among the installed files, a part is made from itself or the extension is no lower-case word, the error of
    /// `write`, and [`PackError::Io`].
    pub fn add(
        &mut self,
        key: &PartKey,
        extension: &str,
        origin: &Origin<'_>,
        write: impl FnOnce(&mut File) -> Result<(), PackError>,
    ) -> Result<(), PackError> {
        let made_from = origin.made_from;
        let origins = self.pack.origins(made_from);
        if made_from.contains(key) || origins.iter().any(|e| e.key() == key) {
            return Err(PackError::invalid(key.to_string(), "made from itself"));
        }
        let (sources, made_from) = self.origins(origin.sources, made_from)?;
        let temporary = self.pack.dir.join(format!(".{}.tmp", key.name()));
        let added = Self::write_part(&temporary, write)
            .and_then(|()| {
                let sha256 = digest(&temporary)?;
                let bytes = fs::metadata(&temporary)
                    .map_err(PackError::io(&temporary))?
                    .len();
                let key = key.clone();
                PartEntry::new(
                    key, extension, sha256, bytes, &self.tool, sources, made_from,
                )
            })
            .and_then(|entry| {
                let entry = entry.with_gaps(origin.gaps.to_vec());
                let entry = match origin.inputs {
                    Some(inputs) => entry.with_inputs(inputs.clone()),
                    None => entry,
                };
                self.put(&temporary, entry)
            });
        if added.is_err() {
            // The error matters, not whether its leftover could be deleted.
            let _ = fs::remove_file(&temporary);
        }
        added?;
        self.clean_up(key);
        Ok(())
    }

    /// The checksums of the sources, with those of the inputs, and the digests of the inputs.
    ///
    /// The inputs' sources are kept too, so that a copy without the inputs still notices a changed
    /// game file.
    #[expect(clippy::type_complexity, reason = "used once, taken apart at once")]
    fn origins(
        &self,
        sources: &[SourceName],
        made_from: &[PartKey],
    ) -> Result<(BTreeMap<SourceName, Checksum>, Vec<(PartKey, Digest)>), PackError> {
        let mut sums = BTreeMap::new();
        for name in sources {
            let sum = self.installed.get(name).ok_or_else(|| {
                PackError::invalid(format!("source {name}"), "not among the installed files")
            })?;
            sums.insert(name.clone(), *sum);
        }
        let mut inputs = Vec::new();
        for key in made_from {
            let entry = self
                .pack
                .index
                .part(key)
                .filter(|_| self.usable(key))
                .ok_or_else(|| PackError::Missing(key.clone()))?;
            sums.extend(entry.sources().clone());
            inputs.push((key.clone(), entry.sha256()));
        }
        Ok((sums, inputs))
    }

    fn write_part(
        temporary: &Path,
        write: impl FnOnce(&mut File) -> Result<(), PackError>,
    ) -> Result<(), PackError> {
        let mut file = File::create(temporary).map_err(PackError::io(temporary))?;
        write(&mut file)?;
        file.sync_all().map_err(PackError::io(temporary))
    }

    /// Gives the part's file its name, then lists it.
    fn put(&mut self, temporary: &Path, entry: PartEntry) -> Result<(), PackError> {
        let path = self.pack.dir.join(entry.file());
        // The same content may be there already, and open in a reader: then it stays.
        if digest(&path).is_ok_and(|d| d == entry.sha256()) {
            fs::remove_file(temporary).map_err(PackError::io(temporary))?;
        } else {
            fs::rename(temporary, &path).map_err(PackError::io(&path))?;
        }
        let mut index = self.pack.index.clone();
        let replaced = index
            .part(entry.key())
            .map(|e| self.pack.dir.join(e.file()));
        // The time a leftover is kept starts now, not when it was written. Set
        // first: after a crash in between, a reader may still need the old file.
        if let Some(old) = replaced.filter(|old| *old != path) {
            let _ = File::options()
                .write(true)
                .open(old)
                .and_then(|f| f.set_modified(SystemTime::now()));
        }
        index.insert(entry);
        write_index(&self.pack.dir, &index)?;
        self.pack.index = index;
        Ok(())
    }

    /// Deletes old files that are parts by name but not listed, except those of other tools.
    ///
    /// `added` is the part this tool just added: if it is one of its own, so are its leftovers. A
    /// file that cannot be deleted, as an open one on Windows, is left for the next time.
    fn clean_up(&self, added: &PartKey) {
        let listed: Vec<&str> = self.pack.index.parts().map(PartEntry::file).collect();
        let Ok(files) = fs::read_dir(&self.pack.dir) else {
            return;
        };
        for file in files.flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            // Whoever wrote a temporary file is gone, since this tool holds the lock.
            let temporary = name.strip_prefix('.').and_then(|n| n.strip_suffix(".tmp"));
            let part = temporary.map_or_else(|| part_of(name), |n| PartKey::new(n, 0).ok());
            let ours = part.is_some_and(|p| !p.is_foreign() || p.name() == added.name());
            let old = file
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP_LEFTOVERS));
            if ours && (temporary.is_some() || old && !listed.contains(&name)) {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}
