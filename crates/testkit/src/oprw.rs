/// What a made-up world file holds. Its texture cells are 4 by 4, so one tree node covers them.
///
/// The game compresses lists of 1,024 bytes and more, so there may be at most 255 samples.
pub struct Oprw {
    pub samples: [u32; 2],
    pub cell_m: f32,
    /// The heights, or empty for 0 everywhere.
    pub heights: Vec<f32>,
    /// The material slot of each sample, or empty for 0 everywhere.
    pub slots: Vec<u8>,
    /// The material of each texture cell, row by row from the south.
    pub cell_materials: [u16; 16],
    pub materials: Vec<&'static str>,
    pub models: Vec<&'static str>,
    pub objects: Vec<(u32, u32, Matrix)>,
    pub roads: Vec<(&'static str, Vec<[f32; 3]>)>,
    /// Where the map entries of each texture cell start, in bytes.
    pub entry_starts: [u32; 16],
    pub entries: Vec<Entry>,
    /// Added to the stored length of the map entries.
    pub wrong_length: u32,
}

/// The axes x, y (up), z and the place, as the game stores them.
pub type Matrix = [[f32; 3]; 4];

#[derive(Clone)]
pub enum Entry {
    /// 28 bytes.
    Forest([f32; 4]),
    Water(Vec<[f32; 2]>),
    /// 16 bytes.
    Other,
}

impl Default for Oprw {
    fn default() -> Self {
        Self {
            samples: [4, 4],
            cell_m: 32.0,
            heights: Vec::new(),
            slots: Vec::new(),
            cell_materials: [0; 16],
            materials: Vec::new(),
            models: Vec::new(),
            objects: Vec::new(),
            roads: Vec::new(),
            entry_starts: [0; 16],
            entries: Vec::new(),
            wrong_length: 0,
        }
    }
}

const NO_TREE: [u8; 5] = [0; 5];

impl Oprw {
    pub fn bytes(&self) -> Vec<u8> {
        let [cols, rows] = self.samples;
        let n = usize::try_from(cols * rows).unwrap();
        let mut o = b"OPRW".to_vec();
        ints(&mut o, &[25, 0, 4, 4, cols, rows]);
        floats(&mut o, &[self.cell_m]);
        o.extend([NO_TREE, NO_TREE].concat());
        ints(&mut o, &[0]);
        // Each leaf of the material tree holds two cells of a row; half of it lies outside.
        let mut leaves = [[0_u16; 2]; 16];
        for (i, pair) in self.cell_materials.chunks(2).enumerate() {
            leaves[i / 2 * 4 + i % 2] = [pair[0], pair[1]];
        }
        tree(
            &mut o,
            leaves.map(|[west, east]| u32::from(east) << 16 | u32::from(west)),
        );
        o.extend(vec![0; n]);
        let mut slots = self.slots.clone();
        slots.resize(n, 0);
        o.extend(slots);
        let mut heights = self.heights.clone();
        heights.resize(n, 0.0);
        floats(&mut o, &heights);
        count(&mut o, self.materials.len());
        for name in &self.materials {
            text(&mut o, name);
            text(&mut o, "");
        }
        count(&mut o, self.models.len());
        for name in &self.models {
            text(&mut o, name);
        }
        ints(&mut o, &[0]);
        o.extend(NO_TREE);
        count(&mut o, self.objects.len() * 60);
        tree(&mut o, self.entry_starts);
        let entries = self.entries();
        ints(
            &mut o,
            &[u32::try_from(entries.len()).unwrap() + self.wrong_length],
        );
        o.extend(vec![0; 16 + n]);
        ints(&mut o, &[0, 0]);
        self.road_net(&mut o);
        for (id, model, matrix) in &self.objects {
            ints(&mut o, &[*id, *model]);
            floats(&mut o, matrix.as_flattened());
            ints(&mut o, &[0]);
        }
        o.extend(entries);
        o
    }

    /// All roads lie in the first cell.
    fn road_net(&self, o: &mut Vec<u8>) {
        count(o, self.roads.len());
        for (model, points) in &self.roads {
            o.extend(u16::try_from(points.len()).unwrap().to_le_bytes());
            floats(o, points.as_flattened());
            o.extend(vec![0; points.len() + 4]);
            text(o, model);
            floats(o, &[0.0; 12]);
        }
        ints(o, &[0; 15]);
    }

    fn entries(&self) -> Vec<u8> {
        let mut o = Vec::new();
        for entry in &self.entries {
            match entry {
                Entry::Forest(corners) => {
                    ints(&mut o, &[25, 0, 0]);
                    floats(&mut o, corners);
                }
                Entry::Water(points) => {
                    ints(&mut o, &[44, 0]);
                    count(&mut o, points.len());
                    floats(&mut o, points.as_flattened());
                }
                Entry::Other => ints(&mut o, &[0; 4]),
            }
        }
        o
    }
}

fn tree(o: &mut Vec<u8>, leaves: [u32; 16]) {
    o.extend([1, 0, 0]);
    ints(o, &leaves);
}

fn ints(o: &mut Vec<u8>, list: &[u32]) {
    o.extend(list.iter().flat_map(|n| n.to_le_bytes()));
}

fn floats(o: &mut Vec<u8>, list: &[f32]) {
    o.extend(list.iter().flat_map(|n| n.to_le_bytes()));
}

fn count(o: &mut Vec<u8>, n: usize) {
    ints(o, &[u32::try_from(n).unwrap()]);
}

fn text(o: &mut Vec<u8>, text: &str) {
    o.extend(text.as_bytes());
    o.push(0);
}
