//! The names and checksums a map pack is built from.

use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::str::FromStr;

use sha1::Digest as _;

use crate::error::PackError;
use crate::table::PartId;

/// The longest name of a terrain or a part.
const MAX_NAME: usize = 64;

/// Whether `s` is safe in a file name on every system: `extra` or lower-case letters and digits,
/// and not a device name of Windows.
fn is_word(s: &str, extra: &[u8]) -> bool {
    let device = matches!(s, "con" | "prn" | "aux" | "nul")
        || (s.len() == 4
            && (s.starts_with("com") || s.starts_with("lpt"))
            && s.ends_with(|c: char| c.is_ascii_digit()));
    !s.is_empty()
        && !device
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
}

/// The game's name of a terrain, in lower case.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TerrainName(String);

impl TerrainName {
    /// Takes the game's world name.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless it is 1 to 64 letters, digits, `_` or `-`, and no device name.
    pub fn new(name: &str) -> Result<Self, PackError> {
        let lower = name.to_ascii_lowercase();
        if lower.len() <= MAX_NAME && is_word(&lower, b"_-") {
            Ok(Self(lower))
        } else {
            Err(PackError::invalid(
                format!("terrain name {name:?}"),
                "1 to 64 letters, digits, _ or -",
            ))
        }
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TerrainName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The name and version of a part.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartKey {
    name: String,
    version: u32,
}

impl PartKey {
    /// Takes a shared part's name, or `x.<owner>.<name>` for a part of another tool.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless each word is lower-case letters, digits or `_`, the whole at
    /// most 64 characters and no device name.
    pub fn new(name: &str, version: u32) -> Result<Self, PackError> {
        let words: Vec<&str> = name.split('.').collect();
        let fits = match words[..] {
            // "index" would make the index's own backups look like parts.
            [shared] => !matches!(shared, "x" | "index") && is_word(shared, b"_"),
            ["x", owner, own] => is_word(owner, b"_") && is_word(own, b"_"),
            _ => false,
        };
        if fits && name.len() <= MAX_NAME {
            Ok(Self {
                name: name.to_owned(),
                version,
            })
        } else {
            Err(PackError::invalid(
                format!("part name {name:?}"),
                "a word of a-z, 0-9 and _, or x.<owner>.<name>",
            ))
        }
    }

    /// The key of a part this crate defines.
    pub(crate) fn shared(id: PartId) -> Self {
        Self {
            name: id.name.to_owned(),
            version: id.version,
        }
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The version.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }

    /// Whether the part belongs to another tool and is not defined by this format.
    #[must_use]
    pub fn is_foreign(&self) -> bool {
        self.name.contains('.')
    }
}

impl fmt::Display for PartKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} version {}", self.name, self.version)
    }
}

/// The name of a game file a part was made from: a PBO's file name, in lower case.
///
/// Tools find the same PBO in different folders and spell it differently, so the folder and the
/// case are left out. Otherwise each tool would think the other's parts outdated.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceName(String);

impl SourceName {
    /// Takes a file name without its folder.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] when it is empty or holds a `/` or `\`.
    pub fn new(file: &str) -> Result<Self, PackError> {
        if file.is_empty() || file.contains(['/', '\\']) {
            let what = format!("source {file:?}");
            return Err(PackError::invalid(what, "a file name without its folder"));
        }
        Ok(Self(file.to_ascii_lowercase()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `s` can end the name of a part's file.
pub(crate) fn is_extension(s: &str) -> bool {
    s.len() <= 16
        && !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn hex(bytes: &[u8], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    bytes.iter().try_for_each(|b| write!(f, "{b:02x}"))
}

fn unhex<const N: usize>(s: &str) -> Result<[u8; N], PackError> {
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let mut out = [0; N];
    let (pairs, rest) = s.as_bytes().as_chunks::<2>();
    let read = rest.is_empty()
        && pairs.len() == N
        && out.iter_mut().zip(pairs).all(|(o, [hi, lo])| {
            nibble(*hi)
                .zip(nibble(*lo))
                .map(|(h, l)| *o = h << 4 | l)
                .is_some()
        });
    if read {
        Ok(out)
    } else {
        let why = format!("{} lower-case hex digits", N * 2);
        Err(PackError::invalid(format!("checksum {s:?}"), why))
    }
}

/// The SHA-1 checksum by which a file of the game is known.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Checksum([u8; 20]);

/// The SHA-256 digest of a part's file.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest([u8; 32]);

impl Checksum {
    /// Takes the raw bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 20]) -> Self {
        Self(bytes)
    }
}

impl Digest {
    /// Takes the raw bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The digest of these bytes.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha2::Sha256::digest(bytes).into())
    }
}

impl fmt::Display for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hex(&self.0, f)
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hex(&self.0, f)
    }
}

impl fmt::Debug for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Checksum({self})")
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({self})")
    }
}

impl FromStr for Checksum {
    type Err = PackError;

    fn from_str(s: &str) -> Result<Self, PackError> {
        unhex(s).map(Self)
    }
}

impl FromStr for Digest {
    type Err = PackError;

    fn from_str(s: &str) -> Result<Self, PackError> {
        unhex(s).map(Self)
    }
}

/// Reads the checksum by which a PBO is known: the SHA-1 it ends with.
///
/// A PBO ends with a 0 byte and the SHA-1 of everything before it. Those 20 bytes are taken as
/// they are, not compared with the content, since that would read the whole file. A file that
/// does not end that way is known by the SHA-1 of all its bytes.
///
/// # Errors
///
/// [`PackError::Io`] when the file cannot be read.
pub fn pbo_checksum(path: &Path) -> Result<Checksum, PackError> {
    let mut file = File::open(path).map_err(PackError::io(path))?;
    let len = file.metadata().map_err(PackError::io(path))?.len();
    if len >= 21 {
        let mut end = [0; 21];
        file.seek(SeekFrom::End(-21))
            .and_then(|_| file.read_exact(&mut end))
            .map_err(PackError::io(path))?;
        if let [0, sum @ ..] = end {
            return Ok(Checksum(sum));
        }
    }
    file.rewind().map_err(PackError::io(path))?;
    let mut hash = sha1::Sha1::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match file.read(&mut buffer).map_err(PackError::io(path))? {
            0 => return Ok(Checksum(hash.finalize().into())),
            n => hash.update(&buffer[..n]),
        }
    }
}
