//! The architecture check: which workspace crates may depend on which (AGENTS.md).

use std::collections::{BTreeMap, BTreeSet};

/// The rules table: each workspace crate and the workspace crates it may depend on.
const RULES: &[(&str, &[&str])] = &[
    ("arma_terrain", &[]),
    ("arma_terrain_bake", &["arma_terrain", "arma_terrain_pack"]),
    ("arma_terrain_pack", &[]),
    ("arma_terrain_testkit", &[]),
    ("xtask", &[]),
];

/// Every violation of the rules table, one line each, sorted.
pub fn violations(links: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut out = Vec::new();
    for (krate, deps) in links {
        let Some((_, allowed)) = RULES.iter().find(|(name, _)| name == krate) else {
            out.push(format!("{krate} is not in the rules table"));
            continue;
        };
        for dep in deps {
            if !allowed.contains(&dep.as_str()) {
                out.push(format!("{krate} may not depend on {dep}"));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
        edges
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.iter().map(|s| (*s).to_owned()).collect()))
            .collect()
    }

    #[test]
    fn allowed_links_pass() {
        let g = graph(&[("arma_terrain_pack", &[]), ("xtask", &[])]);
        assert_eq!(violations(&g), Vec::<String>::new());
    }

    #[test]
    fn forbidden_link_is_reported() {
        let g = graph(&[("arma_terrain_pack", &["xtask"]), ("xtask", &[])]);
        assert_eq!(
            violations(&g),
            vec!["arma_terrain_pack may not depend on xtask"]
        );
    }

    #[test]
    fn unknown_crate_is_reported() {
        let g = graph(&[("viewer", &[])]);
        assert_eq!(violations(&g), vec!["viewer is not in the rules table"]);
    }
}
