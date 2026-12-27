# arma_terrain_bake

Builds the shared parts of a map pack from what `arma_terrain` reads. The contract is `docs/mappack.md`.

- Prints nothing, keeps no global state, starts no threads. The caller opens the files and gets a report.
- `needs` says which facts and files a part needs, without reading a model. Their digest is kept in the pack (`inputs`); a part is built again exactly when it has changed. So everything a part is made from has to be in there. When the text of the same facts changes, raise `needs::FORM`: tools with different versions of this crate share packs.
- A bake never makes a good pack worse: when a PBO that had a say in a part is gone and the part would change, or when a file it could use is missing or damaged now, it ends with `BakeError::Worse`.
- A file that is missing or damaged is a gap of the part, never an error. Only a bad world file, a refusing file system and pack errors end a bake.
- Nothing is guessed: what the game does not say is stored as unknown.
- Changing how a part is worked out raises its version in `arma_terrain_pack`.
- Tests are one program, `tests/it`, on made-up terrains. Models come from a made-up `ModelSource`, since no P3D file can be built.
