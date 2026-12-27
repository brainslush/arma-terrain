# arma-terrain

A Rust library that reads Arma 3 terrain data from a game install and mod folders: PBO, WRP and P3D files, the height grid, roads, objects with their class (tree, bush, rock, wall, building), forest areas, building footprints and View Geometry.

Status: setting up. The first piece is the crate `arma_terrain_pack`: it keeps a terrain as a [map pack](docs/mappack.md), a folder of Parquet files that several tools share.

## Licence
Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
