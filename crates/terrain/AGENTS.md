# arma_terrain

Reads the facts of a terrain from the game's files: PBOs, the merged config, the world file (WRP), models (P3D), roads and icon pictures. It writes nothing.

- Own types only in public signatures, never one of `arma-file-formats`.
- The game puts the height second. The swap to x, y, z happens once, where a file is turned into own types.
- Nothing is made up: what is missing or unreadable is `None`, an error for that one file, or listed as skipped.
- `arma-file-formats` may panic on damaged files or make room for sizes a damaged file claims. Call it through `error::guarded` and check sizes first.
- Joining facts into the parts of a map pack (outlines of rocks and forests, centre lines of walls, runway strips) belongs to the baker.
- Tests are one program, `tests/it`, with builders of made-up game files from `arma_terrain_testkit`. No P3D file can be built; rules on models are tested on `Model::new`.
