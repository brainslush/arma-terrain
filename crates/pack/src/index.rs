//! The index of a map pack: `index.json` as types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::PackError;
use crate::id::{is_extension, Checksum, Digest, PartKey, SourceName, TerrainName};

/// The version of the pack format: the index and the rules of the folder.
pub const FORMAT: u32 = 0;

/// The name of the index file in a pack's folder.
pub(crate) const INDEX_FILE: &str = "index.json";

/// A terrain in one version.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    name: TerrainName,
    display_name: String,
    version: Checksum,
    size_m: f32,
}

impl Terrain {
    /// Takes the terrain's names, the checksum of the PBO holding its world file, and the length
    /// of its side in metres.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless the size is a number over 0.
    pub fn new(
        name: TerrainName,
        display_name: &str,
        version: Checksum,
        size_m: f32,
    ) -> Result<Self, PackError> {
        if !size_m.is_finite() || size_m <= 0.0 {
            return Err(PackError::invalid(
                format!("terrain size {size_m}"),
                "a number over 0",
            ));
        }
        Ok(Self {
            name,
            display_name: display_name.to_owned(),
            version,
            size_m,
        })
    }

    /// The game's name of the terrain.
    #[must_use]
    pub const fn name(&self) -> &TerrainName {
        &self.name
    }

    /// The name shown to people.
    #[must_use]
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    /// The checksum of the PBO that holds the world file.
    #[must_use]
    pub const fn version(&self) -> Checksum {
        self.version
    }

    /// The length of the terrain's side in metres.
    #[must_use]
    pub const fn size_m(&self) -> f32 {
        self.size_m
    }
}

/// What the index says about one part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartEntry {
    key: PartKey,
    file: String,
    bytes: u64,
    sha256: Digest,
    tool: String,
    sources: BTreeMap<SourceName, Checksum>,
    made_from: Vec<(PartKey, Digest)>,
    /// Fields a later version of this crate wrote, kept for it.
    later: Map<String, Value>,
}

impl PartEntry {
    /// Describes a part's file, which is named after the part, its digest and `extension`.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless `extension` is 1 to 16 lower-case letters or digits.
    pub fn new(
        key: PartKey,
        extension: &str,
        sha256: Digest,
        bytes: u64,
        tool: &str,
        sources: BTreeMap<SourceName, Checksum>,
        made_from: Vec<(PartKey, Digest)>,
    ) -> Result<Self, PackError> {
        if !is_extension(extension) {
            return Err(PackError::invalid(
                format!("file extension {extension:?}"),
                "1 to 16 lower-case letters or digits",
            ));
        }
        Ok(Self {
            file: file_name(&key, sha256, extension),
            key,
            bytes,
            sha256,
            tool: tool.to_owned(),
            sources,
            made_from,
            later: Map::new(),
        })
    }

    /// The part's name and version.
    #[must_use]
    pub const fn key(&self) -> &PartKey {
        &self.key
    }

    /// The name of the part's file in the pack's folder.
    #[must_use]
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The size of the file.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The digest of the file.
    #[must_use]
    pub const fn sha256(&self) -> Digest {
        self.sha256
    }

    /// The tool that made the part, with its version.
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// The game files the part was made from.
    #[must_use]
    pub const fn sources(&self) -> &BTreeMap<SourceName, Checksum> {
        &self.sources
    }

    /// The parts this one was made from, as they were then.
    #[must_use]
    pub fn made_from(&self) -> &[(PartKey, Digest)] {
        &self.made_from
    }
}

/// The name of a part's file.
pub(crate) fn file_name(key: &PartKey, sha256: Digest, extension: &str) -> String {
    format!("{}.{:.12}.{extension}", key.name(), sha256.to_string())
}

/// What a map pack holds.
#[derive(Debug, Clone, PartialEq)]
pub struct PackIndex {
    terrain: Terrain,
    parts: BTreeMap<PartKey, PartEntry>,
    /// Fields a later version of this crate wrote, kept for it.
    later: Map<String, Value>,
}

impl PackIndex {
    /// Starts the index of a pack without parts.
    #[must_use]
    pub fn new(terrain: Terrain) -> Self {
        Self {
            terrain,
            parts: BTreeMap::new(),
            later: Map::new(),
        }
    }

    /// The same index without its parts.
    pub(crate) fn without_parts(&self) -> Self {
        Self {
            parts: BTreeMap::new(),
            ..self.clone()
        }
    }

    /// The terrain the pack is about.
    #[must_use]
    pub const fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    /// The parts by name and version.
    pub fn parts(&self) -> impl Iterator<Item = &PartEntry> {
        self.parts.values()
    }

    /// The entry of one part.
    #[must_use]
    pub fn part(&self, key: &PartKey) -> Option<&PartEntry> {
        self.parts.get(key)
    }

    /// Adds a part, in place of one with the same name and version.
    pub fn insert(&mut self, entry: PartEntry) {
        self.parts.insert(entry.key.clone(), entry);
    }

    /// Reads the content of an `index.json`.
    ///
    /// # Errors
    ///
    /// [`PackError::UnknownFormat`] for another pack format, [`PackError::Invalid`] for anything that
    /// is not a valid index.
    pub fn parse(bytes: &[u8]) -> Result<Self, PackError> {
        let json = |e: serde_json::Error| PackError::invalid(INDEX_FILE, e.to_string());
        let FormatOnly { format } = serde_json::from_slice(bytes).map_err(json)?;
        if format != FORMAT {
            return Err(PackError::UnknownFormat(format));
        }
        let raw: RawIndex = serde_json::from_slice(bytes).map_err(json)?;
        let mut index = Self::new(Terrain::new(
            TerrainName::new(&raw.terrain)?,
            &raw.display_name,
            raw.version.parse()?,
            raw.size_m,
        )?);
        index.later = raw.later;
        for part in raw.parts {
            let entry = part.parse()?;
            if index.parts.contains_key(&entry.key) {
                let what = format!("{INDEX_FILE}: {}", entry.key);
                return Err(PackError::invalid(what, "listed twice"));
            }
            index.insert(entry);
        }
        Ok(index)
    }

    /// Writes the content of an `index.json`.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let raw = RawIndex {
            format: FORMAT,
            terrain: self.terrain.name.to_string(),
            display_name: self.terrain.display_name.clone(),
            version: self.terrain.version.to_string(),
            size_m: self.terrain.size_m,
            parts: self.parts.values().map(RawPart::of).collect(),
            later: self.later.clone(),
        };
        let mut out = format!("{:#}", serde_json::json!(raw)).into_bytes();
        out.push(b'\n');
        out
    }
}

#[derive(Deserialize)]
struct FormatOnly {
    format: u32,
}

#[derive(Serialize, Deserialize)]
struct RawIndex {
    format: u32,
    terrain: String,
    display_name: String,
    version: String,
    size_m: f32,
    parts: Vec<RawPart>,
    #[serde(flatten)]
    later: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct RawPart {
    name: String,
    version: u32,
    file: String,
    bytes: u64,
    sha256: String,
    tool: String,
    sources: BTreeMap<String, String>,
    made_from: Vec<RawInput>,
    #[serde(flatten)]
    later: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct RawInput {
    name: String,
    version: u32,
    sha256: String,
}

impl RawPart {
    fn of(entry: &PartEntry) -> Self {
        Self {
            name: entry.key.name().to_owned(),
            version: entry.key.version(),
            file: entry.file.clone(),
            bytes: entry.bytes,
            sha256: entry.sha256.to_string(),
            tool: entry.tool.clone(),
            sources: entry
                .sources
                .iter()
                .map(|(name, sum)| (name.to_string(), sum.to_string()))
                .collect(),
            made_from: entry
                .made_from
                .iter()
                .map(|(key, digest)| RawInput {
                    name: key.name().to_owned(),
                    version: key.version(),
                    sha256: digest.to_string(),
                })
                .collect(),
            later: entry.later.clone(),
        }
    }

    fn parse(self) -> Result<PartEntry, PackError> {
        let sources = self
            .sources
            .into_iter()
            .map(|(name, sum)| Ok((SourceName::new(&name)?, sum.parse()?)))
            .collect::<Result<_, PackError>>()?;
        let made_from = self
            .made_from
            .into_iter()
            .map(|i| Ok((PartKey::new(&i.name, i.version)?, i.sha256.parse()?)))
            .collect::<Result<_, PackError>>()?;
        let extension = self.file.rsplit('.').next().unwrap_or_default();
        let mut entry = PartEntry::new(
            PartKey::new(&self.name, self.version)?,
            extension,
            self.sha256.parse()?,
            self.bytes,
            &self.tool,
            sources,
            made_from,
        )?;
        entry.later = self.later;
        if entry.file == self.file {
            Ok(entry)
        } else {
            let why = format!("the file of {} must be {}", entry.key, entry.file);
            Err(PackError::invalid(
                format!("file name {:?}", self.file),
                why,
            ))
        }
    }
}
