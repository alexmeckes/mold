use mesh_model::{assembly, game, subassemblies::*, *};
use std::collections::BTreeMap;

fn frame(x: f64, y: f64, z: f64) -> Frame64 {
    Frame64 {
        translation: [x, y, z],
        ..Default::default()
    }
}
fn child(name: &str, source: Source, frame: Frame64) -> Child {
    Child {
        path: PathSegment::Named { name: name.into() },
        source,
        frame,
        tolerance: None,
    }
}
fn prototype(name: &str) -> Source {
    Source::Prototype { name: name.into() }
}
fn group_source(name: &str) -> Source {
    Source::Group { name: name.into() }
}
fn base() -> assembly::Output {
    let mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [1; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    assembly::Output {
        parts: [(
            "panel".into(),
            assembly::ResolvedPart {
                mesh,
                pivot: [0.; 3],
                sockets: BTreeMap::new(),
            },
        )]
        .into(),
        instances: vec![assembly::ResolvedInstance {
            name: "panel_source".into(),
            part: "panel".into(),
            frame: assembly::Frame {
                translation: [0., 0., 2.],
                ..Default::default()
            },
        }],
    }
}
fn inner() -> Group {
    Group {
        name: "inner".into(),
        origin: frame(0., 0., 2.),
        tolerance: 1e-8,
        children: vec![child(
            "panel",
            prototype("panel_source"),
            Frame64::default(),
        )],
        sockets: [("edge".into(), frame(1., 0., 2.))].into(),
    }
}
fn json(bytes: &[u8]) -> serde_json::Value {
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + length]).unwrap()
}

#[test]
fn nested_origins_world_sockets_and_shared_mesh_export() {
    let outer = Group {
        name: "outer".into(),
        origin: frame(2., 0., 0.),
        tolerance: 1e-8,
        children: vec![child("nested", group_source("inner"), frame(4., 0., 0.))],
        sockets: BTreeMap::new(),
    };
    let rotated = Frame64 {
        translation: [10., 0., 0.],
        rotation: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
    };
    let roots = [
        child("left", group_source("outer"), rotated.clone()),
        child("right", group_source("outer"), frame(20., 0., 0.)),
    ];
    let output = resolve(&base(), &[inner(), outer], &roots).unwrap();
    assert_eq!(output.assembly.parts.len(), 1);
    assert_eq!(
        output.assembly.instances[0].frame.translation,
        [10., 2., 0.]
    );
    assert_eq!(
        output.assembly.instances[1].frame.translation,
        [22., 0., 0.]
    );
    assert_eq!(output.nodes[1].parent, Some(0));
    assert_eq!(output.nodes[2].parent, Some(1));
    assert_eq!(output.nodes[1].local_frame.translation, [2., 0., 0.]);
    assert_eq!(output.nodes[2].local_frame, Frame64::default());
    assert_eq!(
        output.nodes[1].world_socket("edge").unwrap().translation,
        [10., 3., 0.]
    );
    let bytes = game::assembly_export::glb_subassemblies(&output, &Default::default()).unwrap();
    let gltf = json(&bytes);
    assert_eq!(gltf["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(gltf["nodes"][0]["children"], serde_json::json!([1, 4]));
    assert_eq!(gltf["nodes"][1]["children"], serde_json::json!([2]));
    assert_eq!(gltf["nodes"][2]["matrix"][12], 2.);
    assert_eq!(gltf["nodes"][3]["mesh"], gltf["nodes"][6]["mesh"]);
    assert_eq!(gltf["nodes"][3]["matrix"][14], 0.);
    assert_eq!(gltf["nodes"][7]["name"], "edge");
    // Mesh-space corners remain shared; the independent first world corner is
    // Rz(90) * [-1,-1,0] + [10,2,0] = [11,1,0].
    let world = output.nodes[2].world_frame.transform_point([-1., -1., 0.]);
    assert_eq!(world, [11., 1., 0.]);
    let mut corrupted = output;
    corrupted.nodes[2].parent = Some(2);
    assert!(game::assembly_export::glb_subassemblies(&corrupted, &Default::default()).is_err());
}

#[test]
fn f64_composition_precedes_the_single_checked_boundary_and_uses_strictest_tolerance() {
    let mut group = inner();
    group.origin = Frame64::default();
    group.tolerance = 0.;
    group.children[0].frame = frame(-16_777_216., 0., 0.);
    let roots = [child(
        "placed",
        group_source("inner"),
        frame(16_777_216.25, 0., 0.),
    )];
    let output = resolve(&base(), &[group.clone()], &roots).unwrap();
    assert_eq!(
        output.assembly.instances[0].frame.translation,
        [0.25, 0., 2.]
    );
    group.children[0].frame = Frame64::default();
    group.tolerance = 1.;
    let mut strict = child("placed", group_source("inner"), frame(0.1, 0., 0.));
    strict.tolerance = Some(0.);
    assert!(resolve(&base(), &[group.clone()], &[strict]).is_err());
    let relaxed = child("placed", group_source("inner"), frame(0.1, 0., 0.));
    assert!(resolve(&base(), &[group], &[relaxed]).is_ok());
}

#[test]
fn graph_scope_rigid_and_resource_guards_reject_invalid_definitions() {
    let root = child("placed", group_source("inner"), Frame64::default());
    let mut group = inner();
    group.children.push(group.children[0].clone());
    assert!(resolve(&base(), &[group], std::slice::from_ref(&root)).is_err());
    let mut group = inner();
    group.children[0].source = group_source("inner");
    assert!(resolve(&base(), &[group], std::slice::from_ref(&root)).is_err());
    let mut group = inner();
    group.children[0].source = prototype("missing");
    assert!(resolve(&base(), &[group], std::slice::from_ref(&root)).is_err());
    let mut group = inner();
    group.origin.rotation[0][0] = -1.;
    assert!(resolve(&base(), &[group], std::slice::from_ref(&root)).is_err());
    let many = (0..1024)
        .map(|i| {
            child(
                &format!("leaf{i}"),
                prototype("panel_source"),
                Frame64::default(),
            )
        })
        .collect();
    let group = Group {
        children: many,
        ..inner()
    };
    assert!(
        resolve(
            &base(),
            &[group],
            &[
                root.clone(),
                child("extra", prototype("panel_source"), Frame64::default())
            ]
        )
        .is_err()
    );
    let mut chain = vec![inner()];
    for i in 0..8 {
        let source = chain.last().unwrap().name.clone();
        chain.push(Group {
            name: format!("level{i}"),
            children: vec![child("nested", group_source(&source), Frame64::default())],
            ..inner()
        });
    }
    assert!(
        resolve(
            &base(),
            &chain,
            &[child("placed", group_source("level7"), Frame64::default())]
        )
        .is_err()
    );
}

#[test]
fn flat_bytes_and_structured_names_remain_unambiguous() {
    let base = base();
    let flat = resolve(
        &base,
        &[],
        &[child(
            "panel_source",
            prototype("panel_source"),
            Frame64::default(),
        )],
    )
    .unwrap();
    assert_eq!(flat.assembly, base);
    assert_eq!(
        game::assembly_export::glb_subassemblies(&flat, &Default::default()).unwrap(),
        game::assembly_export::glb(&base, &Default::default()).unwrap()
    );
    let roots = [
        child("a/b", group_source("inner"), Frame64::default()),
        child("a", group_source("inner"), Frame64::default()),
    ];
    let output = resolve(&base, &[inner()], &roots).unwrap();
    assert_ne!(output.nodes[1].path, output.nodes[3].path);
    assert_ne!(
        output.assembly.instances[0].name,
        output.assembly.instances[1].name
    );
}

#[test]
fn empty_forests_and_zero_member_definitions_can_be_staged_but_not_exported() {
    let base = base();
    let group = Group {
        children: vec![],
        ..inner()
    };
    let output = resolve(&base, std::slice::from_ref(&group), &[]).unwrap();
    assert!(output.assembly.instances.is_empty());
    assert!(output.nodes.is_empty());
    validate_output(&output).unwrap();
    assert!(game::assembly_export::glb_subassemblies(&output, &Default::default()).is_err());
    let output = resolve(
        &base,
        &[group],
        &[child("empty", group_source("inner"), Frame64::default())],
    )
    .unwrap();
    assert_eq!(output.nodes.len(), 1);
    assert!(output.assembly.instances.is_empty());
    validate_output(&output).unwrap();
    let error = game::assembly_export::glb_subassemblies(&output, &Default::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("assembly output budget"), "{error}");
    let legacy = Output {
        assembly: base.clone(),
        nodes: vec![],
    };
    assert_eq!(
        game::assembly_export::glb_subassemblies(&legacy, &Default::default()).unwrap(),
        game::assembly_export::glb(&base, &Default::default()).unwrap()
    );
}
