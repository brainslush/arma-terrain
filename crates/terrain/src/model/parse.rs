//! From the parser's model to our own.

use std::io::Cursor;

use arma_file_formats::real_virtuality::p3d::{self, ResolutionEnum, ODOL};
use arma_file_formats::real_virtuality::types::XYZTriplet;

use super::{Bounds, Face, Lod, LodKind, Material, Mesh, Model, Selection};
use crate::error::guarded;
use crate::TerrainError;

/// Reads the model called `name`.
pub fn model(name: &str, bytes: &[u8]) -> Result<Model, TerrainError> {
    if bytes.starts_with(b"MLOD") {
        let why = "it is not binarised (MLOD), as the game needs it";
        return Err(TerrainError::unreadable(name, why));
    }
    let file = guarded(name, || ODOL::from_stream(&mut Cursor::new(bytes)))?;
    let kinds = file.resolutions.iter().map(|r| kind(r.res));
    let lods = kinds.zip(&file.lods).map(|(kind, lod)| Lod {
        kind,
        properties: lod
            .named_properties
            .iter()
            .map(|p| (p.property.to_string(), p.value.to_string()))
            .collect(),
        bounds: bounds(&lod.b_min, &lod.b_max),
        mesh: (kind != LodKind::Other).then(|| mesh(lod)),
    });
    let info = &file.model_info;
    let bounds = bounds(&info.bbox_min_pos, &info.bbox_max_pos);
    Model::new(bounds, info.view_density, lods.collect()).map_err(|e| match e {
        TerrainError::Unreadable { why, .. } => TerrainError::unreadable(name, why),
        e => e,
    })
}

const fn kind(resolution: ResolutionEnum) -> LodKind {
    match resolution {
        ResolutionEnum::Geometry => LodKind::Geometry,
        ResolutionEnum::ViewGeometry => LodKind::ViewGeometry,
        ResolutionEnum::FireGeometry => LodKind::FireGeometry,
        ResolutionEnum::Roadway => LodKind::Roadway,
        ResolutionEnum::Paths => LodKind::Paths,
        _ => LodKind::Other,
    }
}

/// The one place where the model's order right, up, forward ends.
const fn height_last(v: &XYZTriplet) -> [f32; 3] {
    [v.x, v.z, v.y]
}

const fn bounds(min: &XYZTriplet, max: &XYZTriplet) -> Bounds {
    Bounds {
        min: height_last(min),
        max: height_last(max),
    }
}

fn mesh(lod: &p3d::Lod) -> Mesh {
    let mut materials: Vec<Material> = lod
        .materials
        .iter()
        .map(|m| Material {
            path: m.material_name.to_string(),
            surface: m
                .surface_file
                .as_ref()
                .map_or_else(String::new, ToString::to_string),
        })
        .collect();
    let mut faces: Vec<Face> = lod
        .faces
        .iter()
        .map(|f| Face {
            points: f.vertex_indices.clone(),
            material: None,
        })
        .collect();
    for (section, range) in lod.sections.iter().zip(lod.section_faces()) {
        let own = section.material.as_ref().map(ToString::to_string);
        let material = if let Some(path) = own.filter(|p| !p.is_empty()) {
            // A material the section names itself.
            materials.push(Material {
                path,
                surface: String::new(),
            });
            u32::try_from(materials.len() - 1).ok()
        } else {
            // Some sections name one that is not there.
            let index = usize::try_from(section.material_index).ok();
            index
                .filter(|&i| i < lod.materials.len())
                .and_then(|i| u32::try_from(i).ok())
        };
        for face in range.and_then(|r| faces.get_mut(r)).into_iter().flatten() {
            face.material = material;
        }
    }
    let selections = lod.named_selection.iter().map(|s| Selection {
        name: s.name.to_string(),
        points: s.selected_vertices.edges.clone(),
        faces: s.selected_faces.edges.clone(),
    });
    Mesh {
        points: lod.vertices.iter().map(height_last).collect(),
        faces,
        selections: selections.collect(),
        materials,
    }
}
