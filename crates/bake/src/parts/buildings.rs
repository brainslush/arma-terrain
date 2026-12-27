//! The part `buildings`.

use arma_terrain_pack::{Building, BuildingKind, Shape};

use super::Built;
use crate::facts::Facts;
use crate::shape::{length, on_map};
use crate::BakeError;

pub fn buildings(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let models = facts.models()?;
    let objects = (0_u32..).zip(facts.objects()?.objects.as_slice());
    let rows = objects.filter_map(|(number, object)| {
        let building = models.get(object.model as usize)?.building.as_ref()?;
        let ring = building.footprint.map(|p| on_map(&object.transform, p));
        Some(Building {
            shape: Shape::Area(vec![ring.to_vec()]),
            object: number,
            height_m: building.height_m * length(&object.transform.z),
            kind: kind(building.kind),
            floors: building.floors,
            enterable: building.enterable,
        })
    });
    Ok(Built::flat(rows.collect()))
}

const fn kind(kind: arma_terrain::BuildingKind) -> BuildingKind {
    use arma_terrain::BuildingKind as Read;
    match kind {
        Read::Residential => BuildingKind::Residential,
        Read::Commercial => BuildingKind::Commercial,
        Read::Military => BuildingKind::Military,
        Read::Industrial => BuildingKind::Industrial,
        Read::Infrastructure => BuildingKind::Infrastructure,
        Read::Transport => BuildingKind::Transport,
        Read::Religious => BuildingKind::Religious,
        Read::Ruin => BuildingKind::Ruin,
        Read::Clutter => BuildingKind::Clutter,
    }
}
