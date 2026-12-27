//! The parts `models`, `model_solids` and `objects`.

use arma_terrain_pack::{write_models, write_solids, Model};

use super::Built;
use crate::facts::Facts;
use crate::BakeError;

pub fn models(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let models = facts.models()?;
    let rows = models.iter().map(|m| Model {
        path: m.path.to_string(),
        class: m.class,
        map: m.map.clone(),
        size: std::array::from_fn(|i| m.bounds.1[i] - m.bounds.0[i]),
    });
    let rows: Vec<Model> = rows.collect();
    Ok(Built {
        unreadable: unreadable(facts)?,
        ..Built::new(move |file| write_models(&rows, file))
    })
}

/// The models that are there and cannot be used.
pub fn unreadable(facts: &Facts<'_>) -> Result<Vec<(String, String)>, BakeError> {
    let models = facts.models()?.iter();
    let models = models.filter_map(|m| Some((m.path.to_string(), m.unreadable.clone()?)));
    Ok(models.collect())
}

pub fn solids(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let models = facts.models()?;
    let solids: Vec<_> = models.iter().map(|m| m.solids.clone()).collect();
    Ok(Built {
        left_out: models.iter().map(|m| m.bad_solids).sum(),
        ..Built::new(move |file| write_solids(&solids, file))
    })
}

pub fn objects<'a>(facts: &'a Facts<'_>) -> Result<Built<'a>, BakeError> {
    let placed = facts.objects()?;
    Ok(Built {
        left_out: placed.left_out,
        ..Built::new(|file| placed.objects.write(file))
    })
}
