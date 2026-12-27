# arma_terrain_pack

The map pack format: the pack folder (index, lock, adding, copying) and each shared part's rows, writer and reader. The contract is `docs/mappack.md`; a change to a part changes the document, the part's version and the tests in the same commit.

- Knows nothing about the game's files. The caller finds them and passes checksums.
- No arrow, parquet or `serde_json` type in a public signature.
- Names starting with `x.` belong to other tools: kept, never read, defined or deleted here.
