# arma-terrain

A Rust library that reads Arma 3 terrain data from a game install and mod folders: PBO, WRP and P3D files, the height grid, roads, objects with their class (tree, bush, rock, wall, building), forest areas, building footprints and View Geometry.

Status: early. Two crates exist; nothing is published yet.

- `arma_terrain` reads the game's files. It writes nothing.
- `arma_terrain_pack` keeps a terrain as a [map pack](docs/mappack.md), a folder of Parquet files that several tools share.

## Reading a terrain
```rust
use arma_terrain::{GameConfig, GameFiles, Model, TerrainError, World};

fn buildings(game: &std::path::Path) -> Result<usize, TerrainError> {
    // Mods go after the game's own folders.
    let files = GameFiles::open(&[game.join("dta"), game.join("addons")])?;
    let config = GameConfig::read(&files)?;
    let classes = config.building_classes();
    let world = World::read(&files, &config.world("Stratis")?.wrp)?;
    let mut count = 0;
    for path in world.models() {
        match Model::read(&files, path) {
            Ok(model) => count += usize::from(model.building(classes.of(path)).is_some()),
            // One bad model is no reason to lose the others.
            Err(gap) => eprintln!("{gap}"),
        }
    }
    Ok(count)
}
```

## Licence
Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
