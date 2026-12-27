//! Which crates a change can affect: the crates holding the changed files and every crate
//! depending on them.

use std::collections::{BTreeMap, BTreeSet};

/// The crates whose tests a change selects.
#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    /// Every crate: a file all crates build from changed.
    All,
    /// These crates; empty when no crate changed.
    Crates(BTreeSet<String>),
}

/// The selection for `changed` paths (relative to the workspace root, `/`-separated).
///
/// `dirs` maps each crate to its folder, `deps` each crate to the workspace crates it depends
/// on (normal, build and dev).
#[must_use]
pub fn select(
    changed: &[&str],
    dirs: &BTreeMap<String, String>,
    deps: &BTreeMap<String, BTreeSet<String>>,
) -> Selection {
    let mut hit = BTreeSet::new();
    for path in changed {
        if BUILD_FILES.contains(path) {
            return Selection::All;
        }
        if let Some((_, krate)) = OUTSIDE.iter().find(|(p, _)| p == path) {
            if dirs.contains_key(*krate) {
                hit.insert((*krate).to_owned());
            }
            continue;
        }
        if let Some(krate) = dirs
            .iter()
            .find(|(_, dir)| path.starts_with(&format!("{dir}/")))
            .map(|(k, _)| k)
        {
            hit.insert(krate.clone());
        }
    }
    // The reverse closure: add every crate depending on one already selected.
    loop {
        let more: Vec<String> = deps
            .iter()
            .filter(|(k, d)| !hit.contains(*k) && d.iter().any(|x| hit.contains(x)))
            .map(|(k, _)| k.clone())
            .collect();
        if more.is_empty() {
            return Selection::Crates(hit);
        }
        hit.extend(more);
    }
}

/// Files every crate builds or tests from.
const BUILD_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "clippy.toml",
    ".config/nextest.toml",
];

/// Files outside the crate folders that a crate's tests read, and that crate.
const OUTSIDE: &[(&str, &str)] = &[("docs/mappack.md", PACK)];

/// The pack crate: its contract test reads `docs/mappack.md`.
const PACK: &str = "arma_terrain_pack";

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn selection_follows_the_rules() {
        let dirs: BTreeMap<String, String> = [
            ("arma_terrain_pack", "crates/pack"),
            ("bake", "crates/bake"),
            ("probe", "tools/probe"),
        ]
        .into_iter()
        .map(|(n, d)| (n.to_owned(), d.to_owned()))
        .collect();
        let deps: BTreeMap<String, BTreeSet<String>> = [
            ("arma_terrain_pack", set(&[])),
            ("bake", set(&["arma_terrain_pack"])),
            ("probe", set(&["bake"])),
        ]
        .into_iter()
        .map(|(n, d)| (n.to_owned(), d))
        .collect();
        let crates = |names: &[&str]| Selection::Crates(set(names));
        let every = ["arma_terrain_pack", "bake", "probe"];
        let cases: &[(&[&str], Selection)] = &[
            (&["tools/probe/src/lib.rs"], crates(&["probe"])),
            (&["crates/pack/src/id.rs"], crates(&every)),
            (&["docs/mappack.md"], crates(&every)),
            (&["Cargo.lock"], Selection::All),
            (&["Cargo.toml"], Selection::All),
            (&["rust-toolchain.toml"], Selection::All),
            (&["clippy.toml"], Selection::All),
            (&[".config/nextest.toml"], Selection::All),
            (&["tools/probe/src/lib.rs", "Cargo.lock"], Selection::All),
            (&["crates/packx/a.rs"], crates(&[])),
            (&["README.md"], crates(&[])),
            (&[], crates(&[])),
        ];
        for (changed, want) in cases {
            assert_eq!(&select(changed, &dirs, &deps), want, "{changed:?}");
        }
    }
}
