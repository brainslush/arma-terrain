//! Repository tooling: `cargo run -q --locked -p xtask -- <arch-check | test-changed>`.

mod arch;
mod changed;

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, ExitCode};

use changed::Selection;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("arch-check") => arch_check(),
        Some("test-changed") => test_changed(),
        _ => {
            eprintln!("usage: xtask arch-check | xtask test-changed");
            return ExitCode::from(2);
        }
    };
    result.unwrap_or_else(|e| {
        eprintln!("xtask: {e}");
        ExitCode::from(2)
    })
}

fn arch_check() -> Result<ExitCode, String> {
    let found = arch::violations(&workspace()?.links);
    for v in &found {
        eprintln!("{v}");
    }
    Ok(if found.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Prints the nextest arguments that pick the crates changed since the fork point with `main` and
/// their dependents.
fn test_changed() -> Result<ExitCode, String> {
    let ws = workspace()?;
    let selection = match changed_files() {
        Ok(files) => {
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            changed::select(&files, &ws.dirs, &ws.test_links)
        }
        Err(e) => {
            eprintln!("test-changed: {e}; running every crate");
            Selection::All
        }
    };
    // Printed, not run: cargo started from inside `cargo run` gets round a build cache wrapped
    // round cargo, and then fails on the cache's read-only files.
    match &selection {
        Selection::All => println!("--workspace"),
        Selection::Crates(c) if c.is_empty() => println!("--workspace -E none()"),
        Selection::Crates(c) => {
            let picked: Vec<String> = c.iter().map(|k| format!("-p {k}")).collect();
            println!("{}", picked.join(" "));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Paths changed since the fork point with `main`: commits, staged, unstaged and untracked.
fn changed_files() -> Result<Vec<String>, String> {
    let base = git(&["merge-base", "main", "HEAD"])?;
    let mut files = git(&["diff", "--name-only", "--no-renames", base.trim()])?;
    files.push_str(&git(&["ls-files", "--others", "--exclude-standard"])?);
    Ok(files.lines().map(str::to_owned).collect())
}

fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("git {}: {e}", args[0]))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("git {}: {e}", args[0]))
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

/// The workspace crates as `cargo metadata` sees them.
struct Workspace {
    /// Each crate's normal and build dependencies on other workspace crates.
    links: BTreeMap<String, BTreeSet<String>>,
    /// The same with dev dependencies: what a crate's tests build against.
    test_links: BTreeMap<String, BTreeSet<String>>,
    /// Each crate's folder, relative to the workspace root.
    dirs: BTreeMap<String, String>,
}

fn workspace() -> Result<Workspace, String> {
    let out = Command::new(cargo())
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let meta: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata output: {e}"))?;
    let root = meta["workspace_root"]
        .as_str()
        .ok_or("cargo metadata: no workspace root")?;
    let packages = meta["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?;
    let names: BTreeSet<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut ws = Workspace {
        links: BTreeMap::new(),
        test_links: BTreeMap::new(),
        dirs: BTreeMap::new(),
    };
    for p in packages {
        let name = p["name"]
            .as_str()
            .ok_or("cargo metadata: a package without a name")?;
        let deps: Vec<(&str, bool)> = p["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| Some((d["name"].as_str()?, d["kind"].as_str() == Some("dev"))))
            .filter(|(d, _)| names.contains(d))
            .collect();
        let pick = |dev: bool| {
            deps.iter()
                .filter(|(_, is_dev)| dev || !is_dev)
                .map(|(d, _)| (*d).to_owned())
                .collect()
        };
        ws.links.insert(name.to_owned(), pick(false));
        ws.test_links.insert(name.to_owned(), pick(true));
        let manifest = p["manifest_path"]
            .as_str()
            .ok_or("cargo metadata: a package without a manifest")?;
        let dir = manifest
            .strip_prefix(root)
            .and_then(|m| m.strip_suffix("/Cargo.toml"))
            .map_or("", |m| m.trim_start_matches('/'));
        ws.dirs.insert(name.to_owned(), dir.to_owned());
    }
    Ok(ws)
}
