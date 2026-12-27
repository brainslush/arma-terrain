//! Paths inside the game.

use std::fmt;

use crate::TerrainError;

/// The path of a file inside the game, such as `a3\map_stratis\stratis.wrp`.
///
/// Always lower case, with backslashes and without one at the start.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GamePath(String);

impl GamePath {
    /// Parses a path in any case, with either kind of slash.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Unreadable`] when nothing is left of it or it holds a control character.
    pub fn new(text: &str) -> Result<Self, TerrainError> {
        let path = normal(text);
        if path.is_empty() || path.chars().any(char::is_control) {
            return Err(TerrainError::unreadable(
                format!("{text:?}"),
                "not a path inside the game",
            ));
        }
        Ok(Self(path))
    }

    /// Parses the path of a model, whose `.p3d` the game's config may leave out.
    ///
    /// # Errors
    ///
    /// As for [`GamePath::new`].
    pub fn model(text: &str) -> Result<Self, TerrainError> {
        let Self(mut path) = Self::new(text)?;
        if path.strip_suffix(".p3d").is_none() {
            path.push_str(".p3d");
        }
        Ok(Self(path))
    }

    /// The path as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GamePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Lower case, backslashes, nothing around it.
pub(crate) fn normal(text: &str) -> String {
    text.trim()
        .replace('/', "\\")
        .trim_matches('\\')
        .to_lowercase()
}
