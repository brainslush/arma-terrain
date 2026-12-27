//! The part `places`: named places, map icons, runways, taxi routes and bridges.

use arma_terrain::{bridge_of, Airfield, BridgeKind};
use arma_terrain_pack::{ObjectClass, Place, PlaceKind, Shape};

use super::{icons, objects, runway, Built};
use crate::facts::Facts;
use crate::shape::on_map;
use crate::BakeError;

pub fn places(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let mut unreadable = objects::unreadable(facts)?;
    let mut rows: Vec<Place> = facts
        .about
        .places
        .iter()
        .map(|place| Place {
            name: place.name.clone(),
            size: place.half_size,
            angle: place.angle_deg,
            ..bare(PlaceKind::Location, Shape::Point(place.at), &place.kind)
        })
        .collect();

    let ground = if facts.has_runway() {
        facts.world.surfaces(facts.files)?
    } else {
        None
    };
    let materials = ground.iter().flat_map(arma_terrain::Surfaces::unreadable);
    unreadable.extend(materials.map(|path| (path.to_string(), "it is no material".to_owned())));
    let spacing_m = facts.world.heights().spacing_m();
    for airfield in &facts.about.airfields {
        if let Some(strip) = runway::strip(airfield, ground.as_ref(), spacing_m) {
            rows.push(Place {
                size: strip.size(),
                angle: strip.angle(),
                ..bare(PlaceKind::Runway, Shape::Area(vec![strip.ring()]), "")
            });
        }
        rows.extend(taxi_routes(airfield));
    }
    objects_on_map(facts, &mut rows)?;
    Ok(Built {
        unreadable,
        ..Built::flat(rows)
    })
}

fn bare(kind: PlaceKind, shape: Shape, detail: &str) -> Place {
    Place {
        shape,
        kind,
        name: String::new(),
        detail: detail.to_owned(),
        size: [0.0; 2],
        angle: 0.0,
    }
}

fn taxi_routes(airfield: &Airfield) -> impl Iterator<Item = Place> + '_ {
    let routes = [
        (PlaceKind::TaxiIn, &airfield.taxi_in),
        (PlaceKind::TaxiOff, &airfield.taxi_off),
    ];
    let routes = routes.into_iter().filter(|(_, route)| !route.is_empty());
    routes.map(|(kind, route)| bare(kind, Shape::Line(route.clone()), ""))
}

/// The bridges, and the objects the map draws an icon for.
fn objects_on_map(facts: &Facts<'_>, rows: &mut Vec<Place>) -> Result<(), BakeError> {
    let models = facts.models()?;
    let bridges: Vec<_> = models.iter().map(|m| bridge_of(&m.path)).collect();
    let names: Vec<Option<String>> = models
        .iter()
        .map(|model| {
            // These have parts of their own, and are far too many.
            let listed = matches!(
                model.class,
                ObjectClass::Tree | ObjectClass::Bush | ObjectClass::Rock | ObjectClass::Wall
            );
            let name = icons::name(&model.map);
            (!listed && facts.icons.contains_key(&name)).then_some(name)
        })
        .collect();
    for object in facts.objects()?.objects.as_slice() {
        let number = object.model as usize;
        if let Some(name) = &names[number] {
            let [x, y, _] = object.transform.origin;
            rows.push(bare(PlaceKind::Icon, Shape::Point([x, y]), name));
        }
        if let Some(kind) = bridges[number] {
            let ([west, south, _], [east, north, _]) = models[number].bounds;
            let ring = [[west, south], [east, south], [east, north], [west, north]];
            let ring = ring.map(|point| on_map(&object.transform, point));
            let detail = match kind {
                BridgeKind::Highway => "highway",
                BridgeKind::Asphalt => "asphalt",
                BridgeKind::Concrete => "concrete",
                BridgeKind::Other => "other",
            };
            rows.push(bare(
                PlaceKind::Bridge,
                Shape::Area(vec![ring.to_vec()]),
                detail,
            ));
        }
    }
    Ok(())
}
