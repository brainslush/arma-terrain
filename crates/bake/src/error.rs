//! What can go wrong while baking.

use arma_terrain::TerrainError;
use arma_terrain_pack::{PackError, SharedPart, SourceName};

/// Why a terrain could not be baked. Parts built before stay in the pack.
#[derive(Debug, thiserror::Error)]
pub enum BakeError {
    /// The game's files could not be read.
    #[error(transparent)]
    Terrain(#[from] TerrainError),
    /// The pack could not be read or written.
    #[error(transparent)]
    Pack(#[from] PackError),
    /// The config has no such world.
    #[error("there is no world {name}, only {}", worlds.join(", "))]
    NoWorld {
        /// The name asked for.
        name: String,
        /// The worlds there are.
        worlds: Vec<String>,
    },
    /// The pack was made with files that are gone or damaged now, so baking would make it poorer.
    /// The part and those after it stay as they were.
    #[error(
        "the pack would get poorer: {}. To bake all the same, delete the pack first",
        loss(pbos, files)
    )]
    Worse {
        /// The PBOs the pack was made with that are not there, or whose config is damaged.
        pbos: Vec<SourceName>,
        /// The files of the game that could be used before and cannot now, by path.
        files: Vec<String>,
    },
    /// This version cannot build the part.
    #[error("{} cannot be baked yet", .0.key())]
    NotBuildable(SharedPart),
}

/// How many files a message names.
const NAMED: usize = 5;

fn loss(pbos: &[SourceName], files: &[String]) -> String {
    let pbos: Vec<&str> = pbos.iter().map(SourceName::as_str).collect();
    let mut parts = Vec::new();
    if !pbos.is_empty() {
        parts.push(format!("it was made with {}", pbos.join(", ")));
    }
    if !files.is_empty() {
        let named = files.iter().take(NAMED).map(String::as_str);
        let named = named.collect::<Vec<_>>().join(", ");
        let more = files.len().saturating_sub(NAMED);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        parts.push(format!("it could use {named}{more}"));
    }
    parts.join("; ")
}
