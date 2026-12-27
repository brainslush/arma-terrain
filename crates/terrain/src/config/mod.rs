//! The game's config: every addon's `config.bin`, merged as the game does it.

mod buildings;
mod icons;
mod merge;
mod number;
mod rap;
mod world;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub use buildings::{BuildingClass, BuildingClasses, ClassParent};
pub use icons::MapIcon;
use rap::{Node, Tree};
pub use world::{Airfield, NamedPlace, WorldConfig};

use crate::{GameFiles, Skipped, TerrainError};

/// A value of the config.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A text as written, not translated.
    Text(String),
    /// A number.
    Number(f32),
    /// A list.
    Array(Vec<Value>),
}

impl Value {
    /// The text as written.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The number, also of a text that is a sum of numbers such as `"0.9 * 16"`.
    #[must_use]
    pub fn number(&self) -> Option<f32> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Text(t) => number::of_text(t),
            Self::Array(_) => None,
        }
    }
}

/// The merged config of an install.
#[derive(Debug)]
pub struct GameConfig {
    tree: Tree,
    /// Texts by key, in lower case, with the place of their PBO in `sources`.
    strings: HashMap<String, (String, usize)>,
    sources: Vec<PathBuf>,
    skipped: Vec<Skipped>,
}

impl GameConfig {
    /// Reads and merges the config of every PBO.
    ///
    /// Addons are merged after those they require, else in the order of the files. Files that
    /// cannot be read are left out and listed in [`GameConfig::skipped`].
    ///
    /// # Errors
    ///
    /// None at present; reading may come to need one.
    pub fn read(files: &GameFiles) -> Result<Self, TerrainError> {
        Ok(merge::read(files))
    }

    /// The class at this path from the root, own or inherited, in any case.
    #[must_use]
    pub fn class(&self, path: &[&str]) -> Option<Class<'_>> {
        let root = Class {
            config: self,
            id: Tree::ROOT,
        };
        path.iter().try_fold(root, |at, name| at.class(name))
    }

    /// The PBOs the config was read from.
    #[must_use]
    pub fn sources(&self) -> &[PathBuf] {
        &self.sources
    }

    /// The PBOs whose config or texts could not be read.
    #[must_use]
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }
}

/// A class of the config. Names and keys are found in any case.
#[derive(Clone, Copy)]
pub struct Class<'a> {
    config: &'a GameConfig,
    id: usize,
}

impl std::fmt::Debug for Class<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Class").field(&self.name()).finish()
    }
}

impl<'a> Class<'a> {
    /// The name as the config spells it.
    #[must_use]
    pub fn name(&self) -> &'a str {
        &self.node().name
    }

    /// The value, own or inherited.
    #[must_use]
    pub fn value(&self, key: &str) -> Option<&'a Value> {
        self.given(key).map(|(value, _)| value)
    }

    /// The value and the place of its PBO in [`GameConfig::sources`].
    fn given(&self, key: &str) -> Option<&'a (Value, usize)> {
        let key = key.to_lowercase();
        self.chain()
            .into_iter()
            .find_map(|c| c.node().values.get(&key))
    }

    /// The text, translated to English when it names a text of the game.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<&'a str> {
        let text = self.value(key)?.text()?;
        let translated = self.translated(text);
        Some(translated.map_or(text, |(text, _)| text))
    }

    /// What the game shows for `$KEY`, and the place of its PBO.
    fn translated(&self, text: &str) -> Option<&'a (String, usize)> {
        let key = text.strip_prefix('$')?;
        self.config.strings.get(&key.to_lowercase())
    }

    /// The number.
    #[must_use]
    pub fn number(&self, key: &str) -> Option<f32> {
        self.value(key)?.number()
    }

    /// The list, empty when there is none.
    #[must_use]
    pub fn array(&self, key: &str) -> &'a [Value] {
        match self.value(key) {
            Some(Value::Array(list)) => list,
            _ => &[],
        }
    }

    /// The class inside this one, own or inherited.
    #[must_use]
    pub fn class(&self, name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        self.chain()
            .into_iter()
            .find_map(|c| c.node().classes.get(&name))
            .map(|&id| Self { id, ..*self })
    }

    /// The classes inside this one: its own as they are defined, then those it inherits.
    #[must_use]
    pub fn classes(&self) -> Vec<Self> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for class in self.chain() {
            let node = class.node();
            for key in &node.order {
                if seen.insert(key) {
                    found.extend(node.classes.get(key).map(|&id| Self { id, ..*self }));
                }
            }
        }
        found
    }

    /// Whether this is the class `name` or inherits from one of that name.
    #[must_use]
    pub fn is_kind_of(&self, name: &str) -> bool {
        self.chain()
            .iter()
            .any(|c| c.name().eq_ignore_ascii_case(name))
    }

    /// The PBOs that give these values, own or inherited, or the texts they name.
    ///
    /// Of several that set a value the last one gives it, so the others are not listed.
    #[must_use]
    pub fn sources(&self, keys: &[&str]) -> BTreeSet<&'a Path> {
        let found = keys.iter().filter_map(|key| self.given(key));
        let places = found.flat_map(|(value, place)| {
            let text = value.text().and_then(|t| self.translated(t));
            [Some(*place), text.map(|(_, place)| *place)]
        });
        self.paths(places.flatten())
    }

    /// The PBOs that define this class and those it inherits from, or change what one inherits
    /// from.
    #[must_use]
    pub fn makers(&self) -> BTreeSet<&'a Path> {
        let chain = self.chain().into_iter();
        self.paths(chain.flat_map(|c| &c.node().makers).copied())
    }

    /// The PBOs that delete a class inside this one or one it inherits from.
    #[must_use]
    pub fn removers(&self) -> BTreeSet<&'a Path> {
        let chain = self.chain().into_iter();
        self.paths(chain.flat_map(|c| &c.node().removers).copied())
    }

    fn paths(&self, places: impl Iterator<Item = usize>) -> BTreeSet<&'a Path> {
        let sources = &self.config.sources;
        let paths = places.filter_map(|at| sources.get(at));
        paths.map(PathBuf::as_path).collect()
    }

    fn node(&self) -> &'a Node {
        self.config.tree.node(self.id)
    }

    /// This class and those it inherits from, nearest first.
    fn chain(&self) -> Vec<Self> {
        let ids = self.config.tree.chain(self.id);
        ids.into_iter().map(|id| Self { id, ..*self }).collect()
    }
}
