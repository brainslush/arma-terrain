# Map packs

A map pack holds one Arma 3 terrain as a folder of files, its **parts**. Several tools share one pack: each reads the parts it needs and adds those that are missing. The crate `arma_terrain_pack` reads and writes packs; this document is the contract for anyone else.

Status: pack format version 0. It may still change without notice. It becomes 1 once a real terrain has gone through more than one tool.

## The folder

```
<packs>/<terrain>/<version>/
  index.json
  heights.<hash>.parquet
  objects.<hash>.parquet
  x.<owner>.<name>.<hash>.<extension>     a part of one tool only
  .lock
```

- `<terrain>`: the game's world name in lower case: letters, digits, `_` and `-`, at most 64.
- `<version>`: the **terrain version**, 40 hex digits. It is the SHA-1 checksum at the end of the PBO that holds the terrain's world file (WRP): the last 20 bytes, after a 0 byte. If the PBO does not end that way, it is the SHA-1 of the whole file. A new terrain version is a new folder; old ones stay.
- `<hash>`: the first 12 hex digits of the file's SHA-256. A part that is built again is therefore a new file.

A part's name is one word of `a-z`, `0-9` and `_`; its file ends in one extension of 1 to 16 characters from `a-z` and `0-9` (`parquet`, `bin`, not `tar.gz`). A name is at most 64 characters long. An index that breaks these rules is refused as a whole. Names in the form `x.<owner>.<name>` belong to other tools. `x`, `index` and names that Windows reserves (`con`, `nul`, ...) are not allowed.

## The index

`index.json` lists what the folder holds:

| Field | Meaning |
|---|---|
| `format` | the version of the pack format, `0` |
| `terrain` | the terrain's name as in the folder |
| `display_name` | the name shown to people |
| `version` | the terrain version |
| `size_m` | the length of the terrain's side in metres |
| `parts` | one entry per part |

And per part:

| Field | Meaning |
|---|---|
| `name`, `version` | which part it is. Two versions of one part may stand side by side. |
| `file` | the file's name, always `<name>.<hash>.<extension>` |
| `bytes`, `sha256` | the file's size and digest |
| `tool` | what made it, with its version |
| `sources` | the game files it was made from: the PBO's file name in lower case, without a folder, and its checksum (made like the terrain version). For facts from the config, only the PBOs that give the values used. The sources of the parts it was made from are included. |
| `made_from` | the parts it was made from: `name`, `version`, `sha256` |
| `gaps` | the game files it needs that could not be used, sorted by `path`, each with `why`: `missing` (no PBO holds it) or `unreadable`. Not there when there are none. The part is usable all the same, but the map has holes there. |
| `inputs` | all the tool looked up to make the part. `sha256` is the digest of it, `form` the number of the way it was written down: digests of two forms say nothing about each other. `with` names the PBOs that had a say without being a source, such as a mod that hides a class; only that they are there matters. Not there when the tool says nothing. |

A reader first looks at `format` and stops at a number it does not know. It ignores fields it does not know. A writer keeps such fields, in the index and in the entries of a part; a new field inside `made_from` needs a new pack format.

## Rules

1. **Reading.** A part is usable when the index lists it in the wanted version, its file has the listed size, and no part it was made from is listed with another digest, all the way down. A part it was made from that is not listed is no obstacle.
2. **Extending.** A tool that has the game's files also compares the sources: a part is usable only when each source is installed with the same checksum. What is not usable is built again. A tool that can look into the PBOs also builds a part again when what it finds there now no longer gives the same `inputs`: a file comes from another PBO, a `missing` file is there, the config says something else. When the `form` is not its own, it compares the names of the sources and the `missing` files instead. It does not replace a part when a source or a PBO in `with` is gone, or when a file is missing or damaged now that is no gap of the part, but tells its user. A folder of another terrain version than the installed one is never extended.
3. A tool never changes or removes a part it does not know, nor its entry.
4. A part is written to `.<name>.tmp`, then renamed; after that the index is replaced the same way. A crash leaves the old index valid.
5. The next writer deletes the files of parts that the index no longer names, a day after they left it, and `.tmp` files. Files of `x.` parts are deleted only by the tool they belong to.
6. One writer at a time: it holds an exclusive lock on the file `.lock` while it builds: `flock` on Linux, `LockFileEx` on Windows. A POSIX `fcntl` or `lockf` lock does not keep others out. Others wait. Readers need no lock.
7. A copy is made from an explicit list of parts and is a pack of its own. Parts of two packs are never mixed: a copy replaces the receiver's pack as a whole.
8. The digests are checked after a transfer, not on every load.

**Versions.** A part's version goes up when its columns, their meaning, or the way they are worked out change. Then the version of every part made from it goes up too, since object and model numbers point from one part into another.

**Adding a part of your own.** Name it `x.<your tool>.<name>`, use any file type with an extension as above, and list the parts whose rows you refer to in `made_from`. Then it is known to be outdated when they change. Nobody else reads or deletes it.

## Conventions

- World metres: `x` east, `y` north, `z` height over the sea. Models use the same order: right, forward, up. The game's own files put the height second.
- Angles are degrees clockwise from north.
- A plane is `a, b, c, d`, with the inside where `a*x + b*y + c*z <= d`.
- Files are Parquet, compressed with zstd. The columns come in the order listed below, with exactly these names and types; further columns may follow. No value may be empty. The key `arma_terrain_part` in the file's metadata names the part and its version, such as `heights 1`.
- In `heights`, `objects` and the parts with flat shapes, rows are ordered by square blocks of 512 m, row by row from the south-west, and a row group ends at the first block border after 16,384 rows. So the statistics of the row groups tell which ones an area needs. An object belongs to the block of its origin, a flat shape to that of the middle of its box. An object or shape may reach out of its block: look at the boxes, not at the blocks.
- Flat shapes are GeoParquet 1.1: WKB in `geometry`, no coordinate system, and the box in `bbox`. The first ring of an area is its outside, the others are holes.

## Parts

### `heights`

Version: 1

One row is one height sample. The grid's first sample is the south-west corner of the terrain. The file's metadata has the numbers of samples from west to east (`cols`) and south to north (`rows`), the metres between them (`spacing_m`), and the samples along a block's side (`block_cells`). Inside a block the samples go row by row, west to east, starting in the south. A side has 2 to 16,384 samples.

| Column | Type | Meaning |
|---|---|---|
| `h` | float32 | metres over the sea |

### `models`

Version: 1

One row is one model used on the terrain. A model's number is its row, counted from 0. A model that is missing or cannot be read has its row too, with the class `other`, an empty `map` and size 0; it is listed in the part's `gaps`, and the box of its objects is their origin.

| Column | Type | Meaning |
|---|---|---|
| `path` | text | the P3D file inside the game |
| `class` | text | `tree`, `bush`, `rock`, `wall`, `building` or `other` |
| `map` | text | the model's own `map` property, empty text when it has none |
| `size_x` | float32 | size of its box in metres: to the right |
| `size_y` | float32 | forward |
| `size_z` | float32 | up |

### `model_solids`

Version: 1

One row is one convex piece of what blocks sight in a model (its View Geometry), in the model's own space. Rows are ordered by model. Made from `models`.

| Column | Type | Meaning |
|---|---|---|
| `model` | uint32 | number of the model |
| `door` | bool | the leaf of a door, which may stand open |
| `min_x` | float32 | lowest corner of its box |
| `min_y` | float32 |  |
| `min_z` | float32 |  |
| `max_x` | float32 | highest corner |
| `max_y` | float32 |  |
| `max_z` | float32 |  |
| `planes` | list of float32 | four numbers per side of the piece |

### `objects`

Version: 2

One row is one placed object, with or without a solid shape. An object's number is its row, counted from 0; other parts name an object by it, not by `id`. A point of the model is taken into the world by `right * x-vector + forward * y-vector + up * z-vector + origin`. Made from `models` and `model_solids`.

| Column | Type | Meaning |
|---|---|---|
| `id` | uint32 | the game's own number of the object, as the world file gives it: the same within one terrain version, not checked for doubles |
| `model` | uint32 | number of the model |
| `xx` | float32 | where one metre to the model's right leads, scale included: east |
| `xy` | float32 | north |
| `xz` | float32 | up |
| `yx` | float32 | where one metre forward leads: east |
| `yy` | float32 | north |
| `yz` | float32 | up |
| `zx` | float32 | where one metre up leads: east |
| `zy` | float32 | north |
| `zz` | float32 | up |
| `x` | float32 | world position of the model's origin: east |
| `y` | float32 | north |
| `z` | float32 | height over the sea |
| `min_x` | float32 | lowest corner of the world box of its solid pieces, or of its model's box without any |
| `min_y` | float32 |  |
| `min_z` | float32 |  |
| `max_x` | float32 | highest corner |
| `max_y` | float32 |  |
| `max_z` | float32 |  |
| `under_water` | bool | its top is below the sea |

### `buildings`

Version: 2

One row is one placed building. Made from `objects`.

| Column | Type | Meaning |
|---|---|---|
| `object` | uint32 | number of the object |
| `height_m` | float32 | height in metres |
| `kind` | text | `residential`, `commercial`, `military`, `industrial`, `infrastructure`, `transport`, `religious`, `ruin` or `clutter` |
| `floors` | uint32 | number of floors, 0 when it is not known |
| `enterable` | bool | soldiers can go inside |
| `geometry` | bytes | its footprint, an area, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `roads`

Version: 1

One row is one road.

| Column | Type | Meaning |
|---|---|---|
| `class` | text | `main` (paved), `track` (unpaved) or `path` (on foot) |
| `width_m` | float32 | width in metres, 0 when it is not known |
| `geometry` | bytes | its centre line, or the paved area, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `forest`

Version: 2

One row is one cell of the game's forest grid, a square, with the tree density at its corners. Cells without trees are not listed. The game's map draws a cell as forest from a mean density of 1.

For a smooth edge, draw the line where the density between the corners is 1, also through cells that are not listed. A corner has the highest density any cell gives it, 0 when none does. When only two opposite corners of a cell reach 1, they hang together if its mean does.

| Column | Type | Meaning |
|---|---|---|
| `sw` | float32 | tree density at the south-west corner |
| `se` | float32 | south-east |
| `nw` | float32 | north-west |
| `ne` | float32 | north-east |
| `geometry` | bytes | an area, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `water`

Version: 1

One row is one pond or river. The sea is where the heights are below 0.

| Column | Type | Meaning |
|---|---|---|
| `kind` | text | `pond`, `river` or `unknown`: the game's world files do not say which |
| `geometry` | bytes | an area, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `places`

Version: 1

One row is one named place, map icon, runway, taxi route or bridge.

| Column | Type | Meaning |
|---|---|---|
| `kind` | text | `location`, `icon`, `runway`, `taxi_in`, `taxi_off` or `bridge` |
| `name` | text | the name shown to people, may be an empty text |
| `detail` | text | the game's own word for the kind, such as `NameVillage` or `bunker`, may be an empty text |
| `size_a` | float32 | half its size in metres across its direction (east when `angle` is 0), as the game gives it; 0 when it has none |
| `size_b` | float32 | the same along its direction (north when `angle` is 0) |
| `angle` | float32 | how far it is turned |
| `geometry` | bytes | a point, a line or an area, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `walls`

Version: 2

One row is one wall or fence. Made from `objects`.

| Column | Type | Meaning |
|---|---|---|
| `object` | uint32 | number of the object |
| `kind` | text | `wall`, `fence`, `fortification` or `other` |
| `width_m` | float32 | width in metres |
| `military` | bool | of military issue |
| `geometry` | bytes | its centre line, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `rocks`

Version: 2

One row is one rock formation, or one rock, as the outline of what a kneeling soldier can hide behind. Rocks are cut 1.0 m above the ground or the sea, whichever is higher; the cut follows the slope, triangle by triangle of `heights`. Pieces of rock less than 0.4 m across both ways do not count, nor does rock no thicker than 1 cm. Gaps narrower than 0.6 m between neighbours are closed and gaps enclosed by rock are filled, so an outline has no holes. It is simplified to 0.15 m.

A rock without an outline at 1.0 m is cut at 0.25 m instead. Such rocks are joined only with each other, and left out inside an outline cut at 1.0 m. Outlines shorter than 0.6 m are left out, and rocks without solid pieces have none; all rocks are in `objects`. Made from `objects`, `model_solids` and `heights`.

| Column | Type | Meaning |
|---|---|---|
| `rocks` | uint32 | how many rocks it stands for |
| `cut_m` | float32 | how far above the ground it is cut: 1.0 or 0.25 |
| `edges` | list of uint32 | for each edge the number of the object it belongs to, the nearest one across a closed gap; the first edge runs from the first point of the ring to the second |
| `geometry` | bytes | an area of one ring, against the clock, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `rock_areas`

Version: 2

One row is one large rock formation, or one large rock, as a simple area: for an overview, not for finding cover. These are the rows of `rocks` cut at 1.0 m whose box is at least 5 m long on its longer side, simplified to 0.5 m, or less where that would change the area by more than a tenth or make the outline cross itself. Made from `rocks`.

| Column | Type | Meaning |
|---|---|---|
| `rocks` | uint32 | how many rocks it stands for |
| `geometry` | bytes | an area of one ring, against the clock, as WKB |
| `bbox` | struct of xmin float32, ymin float32, xmax float32, ymax float32 | the box of the shape |

### `icons`

Version: 1

One row is the picture of one map icon. The pictures come from the game and exist only in packs.

| Column | Type | Meaning |
|---|---|---|
| `name` | text | the icon, as the `detail` of a place names it |
| `png` | bytes | the PNG file |

## Measurements

Taken on 2026-12-27 on one Linux machine: the map files of a private companion tool were converted, then loaded into that tool's own structures. Three runs each, every run in its own process, the middle one shown. "Kept" is the memory still in use after loading.

| Terrain, data | Today's file | Map pack |
|---|---|---|
| Altis, heights | 0.91 s, 65 MB kept, 273 MB peak | 0.13 s, 67 MB kept, 136 MB peak |
| Altis, models, solids and 1.5 million objects | 0.72 s, 186 MB kept, 363 MB peak | 0.47 s, 189 MB kept, 372 MB peak |
| Stratis, heights | 0.24 s, 17 MB kept, 73 MB peak | 0.04 s, 19 MB kept, 39 MB peak |
| Stratis, models, solids and objects | 0.07 s, 18 MB kept, 39 MB peak | 0.05 s, 22 MB kept, 42 MB peak |

- The data itself takes the same memory. The first part a process loads costs 2 to 4 MB once, for the Parquet code. On Altis that is about 1 %; on Stratis, where these parts are small, about 11 %.
- Block sizes of 256, 512 and 1024 m and row groups of 16,384, 65,536 and 262,144 rows made no difference to a full load. Reading the densest square kilometre of Altis (11,710 objects) took 13 ms with 512 m and 16,384 rows, 25 ms with 65,536 and 49 ms with 262,144. Hence 512 m and 16,384 rows.
- Not measured yet: Windows, and loading the other parts.

Baking from the game's files, taken on 2026-12-27 on the same machine (Intel N305, 11 GB memory, NVMe disk) with the game, its DLCs and four mods. All parts but `rocks` and `rock_areas`, three runs each, the middle one shown, game files already in the system's file cache; the first bake after a start of the machine takes longer.

| Terrain | Objects | Bake | Bake again, nothing changed | Peak memory | Pack |
|---|---|---|---|---|---|
| Stratis | 0.16 million | 3.5 s | 2.2 s | 0.5 GB | 19 MB |
| Altis | 1.8 million | 9.4 s | 3.7 s | 1.1 GB | 129 MB |
| Enoch | 2.9 million | 9.7 s | 3.2 s | 1.0 GB | 160 MB |

What `rocks` adds, taken on 2026-12-28 on another machine (AMD Ryzen 7 3700X, 15 GB memory, WSL2) with a dedicated server install, in the same way:

| Terrain | Outlines | Bake without `rocks` | Bake with `rocks` | Bake again, nothing changed | Peak memory | `rocks` |
|---|---|---|---|---|---|---|
| Stratis | 25 thousand | 3.2 s | 16.0 s | 1.8 s | 0.5 GB, the same without | 1.9 MB |
| Altis | 225 thousand | 8.7 s | 128 s | 3.2 s | 1.1 GB, the same without | 14.7 MB |

Rock at the height of the cut that lies outside of the outlines is 2.7 % of the area on Stratis and 3.2 % on Altis, nearly all of it strips along the edges no wider than 0.17 m, which the simplifying leaves out. The largest piece is 1.7 m².

`rock_areas`, made from `rocks` in the pack on the same machine, one run:

| Terrain | Areas | Time | `rock_areas` |
|---|---|---|---|
| Stratis | 1,392 | 0.1 s | 0.2 MB |
| Altis | 8,724 | 0.3 s | 1.1 MB |

The column `id` of `objects`, taken on the same machine: the file grows from 8.7 to 9.4 MB on Stratis and from 96.4 to 104.7 MB on Altis.

The pictures of a dedicated server install are empty stubs. The baker lists them as `unreadable` and leaves them out, and does not replace real ones by them. A pack with `icons` has to be baked from the full game.
