use arma_terrain::{Bounds, Face, Lod, LodKind, Material, Mesh, Model, Selection};

pub const NO_BOUNDS: Bounds = Bounds {
    min: [0.0; 3],
    max: [0.0; 3],
};

/// A LOD with these properties and an empty mesh.
pub fn lod(kind: LodKind, properties: &[(&str, &str)]) -> Lod {
    let own = |(k, v): &(&str, &str)| ((*k).to_owned(), (*v).to_owned());
    Lod {
        kind,
        properties: properties.iter().map(own).collect(),
        bounds: NO_BOUNDS,
        mesh: Some(Mesh::default()),
    }
}

/// A material with this surface.
pub fn material(path: &str, surface: &str) -> Material {
    Material {
        path: path.to_owned(),
        surface: surface.to_owned(),
    }
}

/// A model that is no plant.
pub fn model(lods: Vec<Lod>) -> Model {
    Model::new(NO_BOUNDS, -100.0, lods).unwrap()
}

/// Adds a box of twelve triangles; with a name its points and faces are a selection.
pub fn add_box(mesh: &mut Mesh, min: [f32; 3], max: [f32; 3], name: Option<&str>) {
    let first = u32::try_from(mesh.points.len()).unwrap();
    let first_face = u32::try_from(mesh.faces.len()).unwrap();
    for corner in 0..8 {
        let side = |axis: usize| if corner >> axis & 1 == 0 { min } else { max }[axis];
        mesh.points.push([side(0), side(1), side(2)]);
    }
    // Each side as the four corners around it.
    let sides = [
        [0, 1, 3, 2],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 3, 7, 5],
    ];
    for [a, b, c, d] in sides {
        for corners in [[a, b, c], [a, c, d]] {
            mesh.faces.push(Face {
                points: corners.map(|k| first + k).to_vec(),
                material: None,
            });
        }
    }
    if let Some(name) = name {
        mesh.selections.push(Selection {
            name: name.to_owned(),
            points: (first..first + 8).collect(),
            faces: (first_face..first_face + 12).collect(),
        });
    }
}

/// A LOD with this mesh.
pub fn shaped(kind: LodKind, mesh: Mesh) -> Lod {
    Lod {
        mesh: Some(mesh),
        ..lod(kind, &[])
    }
}
