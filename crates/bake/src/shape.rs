//! Taking shapes of a model to their place in the world.

use arma_terrain::Placement;
use arma_terrain_pack::Transform;

/// The lowest and the highest corner.
pub type Box3 = ([f32; 3], [f32; 3]);

pub const fn transform(placement: &Placement) -> Transform {
    Transform {
        x: placement.right,
        y: placement.forward,
        z: placement.up,
        origin: placement.origin,
    }
}

/// Where a point of the model lies on the map.
pub fn on_map(transform: &Transform, [right, forward]: [f32; 2]) -> [f32; 2] {
    let [x, y, _] = transform.apply([right, forward, 0.0]);
    [x, y]
}

pub fn length(vector: &[f32]) -> f32 {
    vector.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// Whether the corners are numbers and the right way round.
pub fn is_box((min, max): Box3) -> bool {
    let mut sides = min.iter().zip(&max);
    // The size too: two numbers may be too far apart to have one.
    sides.all(|(a, b)| a <= b && (b - a).is_finite())
}

/// The box round placed boxes of a model.
pub fn world_box(transform: &Transform, boxes: &[Box3]) -> Box3 {
    let axes = [transform.x, transform.y, transform.z];
    let mut all = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for (min, max) in boxes {
        for side in 0..3 {
            let (mut low, mut high) = (transform.origin[side], transform.origin[side]);
            for (axis, (min, max)) in axes.iter().zip(min.iter().zip(max)) {
                let ends = (axis[side] * min, axis[side] * max);
                low += ends.0.min(ends.1);
                high += ends.0.max(ends.1);
            }
            all.0[side] = all.0[side].min(low);
            all.1[side] = all.1[side].max(high);
        }
    }
    all
}
