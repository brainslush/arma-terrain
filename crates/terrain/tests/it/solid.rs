use std::time::{Duration, Instant};

use arma_terrain::{Face, LodKind, Mesh, Model, Selection, SolidPiece};

use crate::common::model::{add_box, lod, material, model, shaped, NO_BOUNDS};

const UNIT: ([f32; 3], [f32; 3]) = ([0.0; 3], [1.0; 3]);

/// Boxes one metre wide, each three metres further to the right.
fn boxes(names: &[Option<&str>]) -> Mesh {
    let mut mesh = Mesh::default();
    let mut right = 0.0;
    for name in names {
        add_box(&mut mesh, [right, 0.0, 0.0], [right + 1.0, 1.0, 1.0], *name);
        right += 3.0;
    }
    mesh
}

fn solids(mesh: Mesh) -> Vec<SolidPiece> {
    model(vec![shaped(LodKind::ViewGeometry, mesh)]).solids()
}

fn inside(piece: &SolidPiece, [x, y, z]: [f32; 3]) -> bool {
    let planes = &piece.planes;
    planes
        .iter()
        .all(|[a, b, c, d]| a * x + b * y + c * z <= *d)
}

#[test]
fn a_box_is_one_piece_with_six_planes() {
    let mut mesh = Mesh::default();
    add_box(
        &mut mesh,
        [1.0, 2.0, 3.0],
        [2.0, 4.0, 6.0],
        Some("Component01"),
    );
    let pieces = solids(mesh);
    let [piece] = &pieces[..] else {
        panic!("{pieces:?}")
    };
    assert_eq!(piece.planes.len(), 6);
    assert_eq!(piece.bounds.min, [1.0, 2.0, 3.0]);
    assert_eq!(piece.bounds.max, [2.0, 4.0, 6.0]);
    assert!(inside(piece, [1.5, 3.0, 5.9]));
    for outside in [[0.9, 3.0, 4.0], [1.5, 4.1, 4.0], [1.5, 3.0, 6.1]] {
        assert!(!inside(piece, outside), "{outside:?}");
    }
    assert!(!piece.door);
}

#[test]
fn a_turned_box_has_no_side_twice() {
    // Rounding makes the two triangles of a side differ a little, also in the first number the
    // planes are sorted by.
    let turn = |[x, y, z]: [f32; 3], [i, j]: [usize; 2], angle: f32| {
        let mut p = [x, y, z];
        let (sin, cos) = angle.sin_cos();
        (p[i], p[j]) = (p[i] * cos - p[j] * sin, p[i] * sin + p[j] * cos);
        p
    };
    for step in 0_u8..200 {
        let angle = f32::from(step) * 0.031;
        let mut mesh = Mesh::default();
        add_box(&mut mesh, [0.0; 3], [0.3, 0.4, 0.5], Some("Component01"));
        for point in &mut mesh.points {
            *point = turn(turn(*point, [0, 1], angle), [1, 2], 0.7);
        }
        assert_eq!(solids(mesh)[0].planes.len(), 6, "{angle}");
    }
}

#[test]
fn geometry_stands_in_without_view_geometry() {
    let geometry = shaped(LodKind::Geometry, boxes(&[Some("component1")]));
    let view = shaped(LodKind::ViewGeometry, boxes(&[None, Some("component1")]));
    assert_eq!(model(vec![geometry.clone()]).solids().len(), 1);
    assert_eq!(model(vec![geometry, view]).solids().len(), 2);
    let fire = shaped(LodKind::FireGeometry, boxes(&[None]));
    assert_eq!(model(vec![fire]).solids(), []);
}

#[test]
fn faces_outside_every_component_are_one_more_piece() {
    let pieces = solids(boxes(&[None, Some("Component01"), None]));
    let widths: Vec<_> = pieces
        .iter()
        .map(|p| (p.bounds.min[0], p.bounds.max[0]))
        .collect();
    assert_eq!(widths, [(3.0, 4.0), (0.0, 7.0)]);
}

#[test]
fn open_surfaces_become_slabs() {
    // Two sheets of a tent: upright, facing right.
    let sheet =
        |right: f32| [[0.0, 0.0], [2.0, 0.0], [2.0, 3.0], [0.0, 3.0]].map(|[y, z]| [right, y, z]);
    let face = |first: u32| Face {
        points: (first..first + 4).collect(),
        material: None,
    };
    let line = Face {
        points: vec![0, 1],
        material: None,
    };
    let pieces = solids(Mesh {
        points: [sheet(0.0), sheet(0.0)].concat(),
        faces: vec![face(0), face(4), line],
        ..Mesh::default()
    });
    assert_eq!(pieces.len(), 2);
    let slab = &pieces[0];
    assert_eq!(slab.planes.len(), 6);
    assert_eq!(slab.bounds.min, [-0.05, 0.0, 0.0]);
    assert_eq!(slab.bounds.max, [0.05, 2.0, 3.0]);
}

#[test]
fn leaves_are_not_solid_and_wood_is() {
    let solid = |density, coef, path| {
        let mut mesh = Mesh::default();
        add_box(&mut mesh, UNIT.0, UNIT.1, Some("Component01"));
        if let Some(path) = path {
            mesh.materials = vec![material(path, "")];
            mesh.faces.iter_mut().for_each(|f| f.material = Some(0));
        }
        let lods = vec![
            shaped(LodKind::ViewGeometry, mesh),
            lod(LodKind::Geometry, &[("ViewDensityCoef", coef)]),
        ];
        let model = Model::new(NO_BOUNDS, density, lods).unwrap();
        model.solids().len() == 1
    };
    let foliage = Some(r"a3\Foliage_green.rvmat");
    assert!(!solid(-11.0, "10", foliage));
    assert!(!solid(-11.0, "10", None));
    assert!(solid(-11.0, "10", Some("wood.rvmat")));
    // So dense that nobody sees through a centimetre of it.
    assert!(solid(-9000.0, "10", foliage));
    assert!(!solid(-9000.0, "10000", foliage));
    // No plant.
    assert!(solid(-100.0, "1", foliage));
    assert!(solid(0.0, "1", foliage));
}

#[test]
fn a_door_leaf_is_marked() {
    let door = |name: &str, points: u32| {
        let mut mesh = boxes(&[Some("Component01"), Some("Component02")]);
        mesh.selections.push(Selection {
            name: name.to_owned(),
            points: (0..points).collect(),
            faces: Vec::new(),
        });
        let pieces = solids(mesh);
        pieces.iter().map(|p| p.door).collect::<Vec<_>>()
    };
    assert_eq!(door("Door_1", 5), [true, false]);
    assert_eq!(door("Door_1", 4), [false, false]);
    for name in ["door_1_handle", "door_", "doors_1"] {
        assert_eq!(door(name, 8), [false, false], "{name}");
    }
}

#[test]
fn a_model_with_very_many_faces_does_not_hang() {
    // Triangles all over a ball, each with a plane of its own, and as many to walk on.
    let mut ball = Mesh::default();
    let mut ground = Mesh::default();
    for i in 0_u16..50_000 {
        let up = f32::from(i) / 25_000.0 - 1.0;
        let (sin, cos) = (f32::from(i) * 2.4).sin_cos();
        let out = (1.0 - up * up).sqrt();
        let [x, y, z] = [cos * out, sin * out, up].map(|n| n * 100.0);
        let first = u32::from(i) * 3;
        let face = Face {
            points: vec![first, first + 1, first + 2],
            material: None,
        };
        let corners = [[x, y, z], [x - y, y + x, z], [x, y - z, z + y]];
        ball.points.extend(corners);
        ball.faces.push(face.clone());
        // Far away from the ball, so that no roof is found.
        let flat = [[900.0, 0.0, 0.0], [901.0, 0.0, 0.0], [900.0, 1.0, 0.0]];
        ground.points.extend(flat);
        ground.faces.push(face);
    }
    let mut house = lod(LodKind::Geometry, &[("map", "house")]);
    house.bounds.max = [1.0; 3];
    let model = model(vec![
        house,
        shaped(LodKind::ViewGeometry, ball),
        shaped(LodKind::Roadway, ground),
    ]);
    let start = Instant::now();
    assert!(model.solids()[0].planes.len() > 10_000);
    assert!(!model.building(None).unwrap().enterable);
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn points_that_are_no_numbers_do_no_harm() {
    let mut mesh = boxes(&[Some("Component01")]);
    mesh.points[7] = [f32::NAN, 0.0, f32::INFINITY];
    for piece in solids(mesh) {
        assert!(piece.planes.as_flattened().iter().all(|n| n.is_finite()));
    }
}
