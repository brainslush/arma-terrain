# arma-terrain: guide for humans and coding agents

A Rust library that reads Arma 3 terrain data from a game install and mod folders: PBO archives, WRP worlds, P3D models, the height grid, roads, objects with their class, forest areas, building footprints and heights, and View Geometry pieces. Design (local, not in git): `docs/superpowers/specs/2026-12-27-map-pack-design.md`, and §6.4 of the hotwash design.

Status: `arma_terrain`, `arma_terrain_pack` and `arma_terrain_bake` exist; the part `rocks` cannot be baked yet.

Users: a private companion tool (first), and hotwash's baker and viewer.

## Crates
| Crate | Owns |
|---|---|
| `arma_terrain` | reads the game's files |
| `arma_terrain_pack` | the map pack format: index, rules, reading and writing each shared part (`docs/mappack.md` is the contract) |
| `arma_terrain_bake` | builds the shared parts from what `arma_terrain` reads |
| `arma_terrain_testkit` | builders of made-up game files, for tests only |

## Vocabulary
- **Terrain**: one Arma world as the game loads it (for example Altis), with its PBOs.
- **World**: the WRP file of a terrain: height grid, object placements, roads.
- **Model**: a P3D file. Its LODs include View Geometry (what blocks sight) and its `map` property (tree, bush, rock, ...).
- **Solid piece**: a convex part of a model, from View Geometry, given by the planes of its sides.
- **Surface**: the ground texture under a height sample.
- **Map pack**: one terrain as a folder of parts, shared by all tools that use the terrain.
- **Part**: one file of a map pack with its own version. Names starting with `x.` belong to other tools.
- **Object class**: what an object is for a map: `Tree`, `Bush`, `Rock`, `Wall`, `Building`, `Other`.

## Rules
- No dependency on hotwash, on any viewer, or on any caller. Callers depend on this crate, never the other way round.
- Game files are read, never copied into the repo. Fixtures are synthetic (built in the test) or from the VR world only.
- `arma-file-formats` comes from the brainslush fork by git until upstream has the fixes. crates.io forbids git dependencies, so publishing waits until then.
- The public API returns this crate's own types, never `arma-file-formats` types (M-DONT-LEAK-TYPES).
- `arma_terrain` only reads: no caching on disk, no global state. Files are written by `arma_terrain_pack` alone, where the caller says.

## Parse, don't validate
Parse every input once at the boundary into a domain type. Domain types have private fields and a parser returning `Result`; there is no other way to construct them.

```rust
pub struct WorldSize(u32); // metres along one side, a power-of-two multiple of the cell size

impl TryFrom<u32> for WorldSize {
    type Error = WorldSizeError;
    fn try_from(m: u32) -> Result<Self, Self::Error> {
        if m == 0 { Err(WorldSizeError::Zero) } else { Ok(Self(m)) }
    }
}
```

Use enums and typestate for states, so invalid states cannot be represented. Every parser gets `proptest` tests.

Parse every file this way: a PBO header, a WRP section, a P3D LOD.

## Tests
- **What to test:** our own decisions only: parsers, rules, format contracts, the playback model. Do not test what a dependency already does (serde, parquet, arrow, axum, Leptos, std). A round trip is tested only for our own formats.
- **How many:** one test per rule, named after the rule. Before adding a test, search the tests for that rule; add a case to an existing table test or proptest instead of writing a near-copy. Test through the crate's public API, not private helpers. A test that repeats another one at a different layer is deleted.
- **When to run:** while working, `mise run test:changed` (the changed crates and the crates that depend on them). `mise run check` runs once, before handing work back or committing. Subagents run only `test:changed`; the agent that coordinates runs the full gate, once. hk runs the fast checks, not the tests.
- **Review:** a reviewer checks new tests against these rules. `cargo-mutants` may be run by hand on one crate to find code no test catches; it is not part of the gate.

## The gate and workflow
- **Definition of done: `mise run check` exits 0.** It runs `check:fmt`, `check:clippy` (pedantic, `-D warnings`), `check:test` (nextest), `check:deny`, `check:machete`, `check:arch` (xtask), `check:typos`, `check:gitleaks` and `check:private`. Adding a workspace crate requires adding it to the rules table in `xtask/src/arch.rs`.
- Run cargo only through `mise run ...` or `mise exec -- ...`. The toolchain is pinned in `mise.toml` and `rust-toolchain.toml`.
- Git hooks run through `hk` (typos, gitleaks, private names before commit). Do not bypass them.
- Designs and implementation plans (`docs/superpowers/`) are working notes: git-ignored, never committed. What others need to know goes into the docs, the contracts and the issues.
- Commits: short imperative subject, then a blank line and the trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` when an agent wrote the change. Never push unless asked.
- Lints (workspace-wide, once crates exist): `clippy::pedantic` warn, `unsafe_code` forbid, `unwrap_used` and `expect_used` denied outside tests.

## Public repo rules
This repo is public. Nothing may enter it, in files, commit messages, issues or PRs, that:
- names the private companion tool, its repo, its viewer or its map cache. Write "a private companion tool";
- is game-derived data (map packs, models, textures, terrain files) or a real recorded run. Fixtures are synthetic or from the VR world;
- names host names, IPs, passwords, players or Steam IDs.

Public texts are English. `check:private` reads a git-ignored `.private-words` file (one word per line, `#` comments) and fails when a word appears in a file or a commit message. Without the file it is skipped; keep a copy in every working copy.

## Rust guidelines
We follow the [Microsoft Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines). Rules we apply, and how each is checked ("clippy" = the gate catches it, "review" = a reviewer checks it):

| Rule | Checked by |
|---|---|
| M-UNSAFE, M-UNSOUND: no unsafe code | clippy (`unsafe_code = "forbid"`) |
| M-STATIC-VERIFICATION: use the compiler and lints | clippy (pedantic, `-D warnings`) |
| M-PANIC-ON-BUG: bugs panic, expected failures are errors; no `unwrap`/`expect` in production code | clippy (`unwrap_used`, `expect_used`) |
| M-LINT-OVERRIDE-EXPECT: use `#[expect]`, not `#[allow]` | review |
| M-STRONG-TYPES, M-STRONG-TYPES-GUARD: proper type family, newtypes guard invariants | review |
| M-ERRORS-CANONICAL-STRUCTS: errors are canonical structs or typed enums | review |
| M-DI-HIERARCHY: prefer types over generics, generics over `dyn` | review |
| M-AVOID-STATICS: no global state; wire dependencies in the binary | review |
| M-DONT-LEAK-TYPES: do not leak external types in public APIs | review |
| M-PUBLIC-DEBUG: public types implement `Debug` | review |
| M-LOG-NOT-PRINT: production code uses telemetry, not `println!` | review |
| M-FIRST-DOC-SENTENCE: doc comments start with one short sentence | review |
| M-CARGO-WORKSPACE: shared settings come from the workspace `Cargo.toml` | review |
| M-TAUTOLOGICAL-TESTS: tests must not restate the implementation | review |
