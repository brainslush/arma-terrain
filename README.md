# arma-terrain

A Rust library that reads Arma 3 terrain data from a game install and mod folders: PBO, WRP and P3D files, the height grid, roads, objects with their class (tree, bush, rock, wall, building), forest areas, building footprints and View Geometry.

Status: early. Nothing is published yet.

- `arma_terrain` reads the game's files. It writes nothing.
- `arma_terrain_pack` keeps a terrain as a [map pack](docs/mappack.md), a folder of Parquet files that several tools share.
- `arma_terrain_bake` builds such a map pack from an installed game.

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

## Baking a map pack
```rust
use arma_terrain::GameFiles;
use arma_terrain_bake::{bake, BakeError, Request, PARTS};

fn stratis(game: &std::path::Path, packs: &std::path::Path) -> Result<(), BakeError> {
    let files = GameFiles::open(&[game.join("dta"), game.join("addons")])?;
    let request = Request {
        files: &files,
        models: &files,
        world: "Stratis",
        packs,
        parts: &PARTS,
        tool: "my-tool 1.0",
    };
    // Parts that are there and still right are kept.
    let report = bake(&request, &mut |step| println!("{step:?}"))?;
    println!("{} with {} gaps", report.folder.display(), report.gaps.len());
    Ok(())
}
```

## Licence
Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
