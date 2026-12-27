use arma_terrain::{
    Face, GameFiles, GamePath, Lod, LodKind, Mesh, Model, ObjectClass, Selection, TerrainError,
};
use proptest::prelude::*;
use tempfile::tempdir;

use crate::common::model::{lod, material, model, NO_BOUNDS};
use arma_terrain_testkit::pbo::put;

#[test]
fn a_mesh_with_a_point_number_too_high_is_refused() {
    let face = |points: [u32; 3], material| Face {
        points: points.to_vec(),
        material,
    };
    let selection = |points: &[u32], faces: &[u32]| Selection {
        name: "door_1".into(),
        points: points.to_vec(),
        faces: faces.to_vec(),
    };
    let good = Mesh {
        points: vec![[0.0; 3]; 3],
        faces: vec![face([0, 1, 2], Some(0))],
        materials: vec![material("m", "s")],
        selections: vec![selection(&[2], &[0])],
    };
    let new = |mesh: Mesh| {
        let geometry = Lod {
            mesh: Some(mesh),
            ..lod(LodKind::Geometry, &[])
        };
        Model::new(NO_BOUNDS, 0.0, vec![geometry])
    };
    assert!(new(good.clone()).is_ok());
    let bad = [
        Mesh {
            faces: vec![face([0, 1, 3], None)],
            ..good.clone()
        },
        Mesh {
            faces: vec![face([0, 1, 2], Some(1))],
            ..good.clone()
        },
        Mesh {
            selections: vec![selection(&[3], &[])],
            ..good.clone()
        },
        Mesh {
            selections: vec![selection(&[], &[1])],
            ..good
        },
    ];
    for mesh in bad {
        let refused = new(mesh.clone());
        assert!(
            matches!(refused, Err(TerrainError::Unreadable { .. })),
            "{mesh:?}"
        );
    }
}

#[test]
fn the_map_property_comes_from_geometry_first() {
    let house = lod(LodKind::Other, &[("map", "house")]);
    let geometry = lod(LodKind::Geometry, &[("x", "y"), ("Map", " Small Tree ")]);
    let empty = lod(LodKind::Geometry, &[("map", "")]);
    let map = |lods| model(lods).map();
    assert_eq!(
        map(vec![house.clone(), geometry]).as_deref(),
        Some("small tree")
    );
    assert_eq!(map(vec![empty.clone(), house]).as_deref(), Some("house"));
    assert_eq!(map(vec![empty]), None);
}

#[test]
fn class_follows_the_properties() {
    use ObjectClass::{Building, Bush, Other, Rock, Tree, Wall};
    let cases: [(&[(&str, &str)], ObjectClass); 18] = [
        (&[("damage", "no"), ("rock", "1")], Rock),
        (&[("map", "hide"), ("rock", "1")], Rock),
        (&[("MAP", " Rocks ")], Rock),
        (&[("map", "small tree"), ("damage", "tree")], Tree),
        (&[("class", "treehard")], Tree),
        (&[("map", "bush"), ("class", "bushhard")], Bush),
        (&[("map", "fence"), ("damage", "no")], Wall),
        (&[("map", "wall"), ("damage", "wall")], Wall),
        (&[("map", "house"), ("damage", "building")], Building),
        (&[("map", "house"), ("class", "housesimulated")], Building),
        (&[("map", "transmitter")], Building),
        (&[("map", "view-tower")], Building),
        (&[("class", "house")], Building),
        // Loose things.
        (&[("map", "house"), ("class", "thing")], Other),
        (&[("map", "shipwreck"), ("class", "house")], Other),
        // Things the map does not draw.
        (&[("map", "hide"), ("damage", "tent")], Other),
        (&[("damage", "tree")], Other),
        (&[("damage", "no")], Other),
    ];
    for (properties, class) in cases {
        let geometry = model(vec![lod(LodKind::Geometry, properties)]);
        assert_eq!(geometry.class(), class, "{properties:?}");
    }
    // View Geometry adds what Geometry does not say; other LODs do not count.
    let both = model(vec![
        lod(LodKind::Other, &[("map", "rock")]),
        lod(
            LodKind::ViewGeometry,
            &[("map", "tree"), ("class", "house")],
        ),
        lod(LodKind::Geometry, &[("map", "building")]),
    ]);
    assert_eq!(both.class(), Building);
}

#[test]
fn class_falls_back_to_the_surfaces() {
    let class = |kind, properties, surfaces: &[&str]| {
        let mut lod = lod(kind, properties);
        let materials = surfaces.iter().map(|s| material("", s));
        lod.mesh.as_mut().unwrap().materials = materials.collect();
        model(vec![lod]).class()
    };
    let by = |surfaces| class(LodKind::FireGeometry, &[], surfaces);
    assert_eq!(by(&[r"a3\data\Granite.bisurf"]), ObjectClass::Rock);
    assert_eq!(
        by(&["wood.bisurf", "foliage_pine.bisurf"]),
        ObjectClass::Tree
    );
    assert_eq!(by(&["foliage_green.bisurf"]), ObjectClass::Bush);
    // Only the file's name counts.
    assert_eq!(by(&[r"a3\rocks\concrete.bisurf"]), ObjectClass::Other);
    let geometry = class(LodKind::Geometry, &[], &["granite"]);
    assert_eq!(geometry, ObjectClass::Rock);
    // What the map hides is not looked at further.
    let hidden = class(LodKind::Geometry, &[("map", "hide")], &["granite"]);
    assert_eq!(hidden, ObjectClass::Other);
}

#[test]
fn a_missing_model_is_missing_not_unreadable() {
    let dir = tempdir().unwrap();
    put(
        dir.path(),
        "a.pbo",
        "p",
        &[("bad.p3d", b"ODOL"), ("raw.p3d", b"MLOD")],
    );
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    let read = |name| {
        let path = GamePath::new(name).unwrap();
        (Model::read(&files, &path).unwrap_err(), path)
    };
    let (error, path) = read(r"p\none.p3d");
    assert!(matches!(error, TerrainError::Missing(p) if p == path));
    for name in [r"p\bad.p3d", r"p\raw.p3d"] {
        let (error, _) = read(name);
        assert!(matches!(error, TerrainError::Unreadable { what, .. } if what == name));
    }
}

proptest! {
    #[test]
    fn random_models_never_crash(
        version in 28_u32..=75,
        junk in proptest::collection::vec(any::<u8>(), 0..300),
    ) {
        let bytes = [b"ODOL", &version.to_le_bytes()[..], &junk].concat();
        let _ = Model::parse(&bytes);
    }
}
