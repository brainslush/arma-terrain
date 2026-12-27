//! The index of a map pack: `index.json` as types.

use std::collections::{BTreeMap, BTreeSet};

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

/// Why a file of the game could not be used for a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GapReason {
    /// No installed PBO holds it.
    Missing,
    /// It is damaged or of an unknown kind.
    Unreadable,
}

/// A file of the game that a part needs and that could not be used.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Gap {
    /// Its path inside the game.
    pub path: String,
    /// Why it could not be used.
    pub why: GapReason,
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
    gaps: Vec<Gap>,
    inputs: Option<Inputs>,
    /// Fields a later version of this crate wrote, kept for it.
    later: Map<String, Value>,
}

/// All a tool looked up in the game's files to make a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    /// Which way of writing it all down the digest is of. Digests of two forms say nothing
    /// about each other.
    pub form: u32,
    /// The digest.
    pub sha256: Digest,
    /// The PBOs that had a say in it beside the sources, such as one that hides a class. Their
    /// content does not matter, only that they are there.
    pub with: BTreeSet<SourceName>,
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
            gaps: Vec::new(),
            inputs: None,
            later: Map::new(),
        })
    }

    /// The same entry with the files that could not be used, each path once.
    #[must_use]
    pub fn with_gaps(mut self, mut gaps: Vec<Gap>) -> Self {
        gaps.sort();
        gaps.dedup_by(|a, b| a.path == b.path);
        self.gaps = gaps;
        self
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

    /// The same entry with what the tool looked up to make the part.
    #[must_use]
    pub fn with_inputs(mut self, inputs: Inputs) -> Self {
        self.inputs = Some(inputs);
        self
    }

    /// What the tool looked up to make the part, if it says so.
    #[must_use]
    pub const fn inputs(&self) -> Option<&Inputs> {
        self.inputs.as_ref()
    }

    /// The files of the game the part needs and lacks, by path. The part is usable all the same.
    #[must_use]
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gaps: Vec<Gap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inputs: Option<RawInputs>,
    #[serde(flatten)]
    later: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct RawInputs {
    form: u32,
    sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    with: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct RawInput {
    name: String,
    version: u32,
    sha256: String,
}

impl RawInputs {
    fn parse(self) -> Result<Inputs, PackError> {
        let with = self.with.iter().map(|name| SourceName::new(name));
        Ok(Inputs {
            form: self.form,
            sha256: self.sha256.parse()?,
            with: with.collect::<Result<_, _>>()?,
        })
    }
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
            gaps: entry.gaps.clone(),
            inputs: entry.inputs.as_ref().map(|inputs| RawInputs {
                form: inputs.form,
                sha256: inputs.sha256.to_string(),
                with: inputs.with.iter().map(ToString::to_string).collect(),
            }),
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
        )?
        .with_gaps(self.gaps);
        entry.inputs = self.inputs.map(RawInputs::parse).transpose()?;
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
