use mesh_model::{assembly, game, subassemblies::*, *};
use std::collections::BTreeMap;

fn frame(x: f64) -> Frame64 {
    Frame64 {
        translation: [x, 0., 0.],
        ..Default::default()
    }
}
fn child(name: &str, source: Source, x: f64) -> Child {
    Child {
        path: PathSegment::Named { name: name.into() },
        source,
        frame: frame(x),
        tolerance: None,
    }
}
fn group(name: &str) -> Source {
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
                material: 7,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    assembly::Output {
        parts: BTreeMap::from([(
            "panel".into(),
            assembly::ResolvedPart {
                mesh,
                pivot: [0.; 3],
                sockets: BTreeMap::from([("attach".into(), assembly::Frame::default())]),
            },
        )]),
        instances: vec![assembly::ResolvedInstance {
            name: "panel_source".into(),
            part: "panel".into(),
            frame: assembly::Frame::default(),
        }],
    }
}
fn definitions() -> Vec<Group> {
    vec![
        Group {
            name: "inner".into(),
            origin: frame(1.),
            children: vec![child(
                "panel",
                Source::Prototype {
                    name: "panel_source".into(),
                },
                3.,
            )],
            sockets: BTreeMap::from([("edge".into(), frame(2.))]),
            tolerance: 1e-8,
        },
        Group {
            name: "outer".into(),
            origin: frame(4.),
            children: vec![child("nested", group("inner"), 6.)],
            sockets: BTreeMap::new(),
            tolerance: 1e-8,
        },
    ]
}
fn roots() -> Vec<Child> {
    vec![
        child("left", group("outer"), 10.),
        child("right", group("outer"), 20.),
    ]
}
fn bytes(output: &Output) -> Vec<u8> {
    serde_json::to_vec(output).unwrap()
}

#[test]
fn changed_nested_branch_matches_fresh_expansion_and_export_exactly() {
    let base = base();
    let definitions = definitions();
    let mut roots = roots();
    let mut prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        definitions.clone(),
        roots.clone(),
    )
    .unwrap();
    let initial = prepared.clone();
    let unchanged_nodes = bytes(initial.output());
    for x in [11., -0., 12.25, -14.] {
        roots[0].frame = frame(x);
        prepared = prepared.replace_roots(roots.clone()).unwrap();
        let fresh = resolve(&base, &definitions, &roots).unwrap();
        assert_eq!(bytes(prepared.output()), bytes(&fresh));
        assert_eq!(prepared.output().assembly.parts, base.parts);
        assert_eq!(&prepared.output().nodes[3..], &initial.output().nodes[3..]);
        assert_eq!(
            game::assembly_export::glb_subassemblies(prepared.output(), &Default::default())
                .unwrap(),
            game::assembly_export::glb_subassemblies(&fresh, &Default::default()).unwrap()
        );
        validate_output(prepared.output()).unwrap();
    }
    assert_eq!(bytes(initial.output()), unchanged_nodes);
}

#[test]
fn changed_roots_compose_authored_f64_before_the_checked_boundary() {
    let base = base();
    let mut groups = definitions();
    groups[0].origin = Frame64::default();
    groups[0].tolerance = 0.;
    groups[0].children[0].frame = frame(-16_777_216.);
    let mut roots = vec![child("placed", group("inner"), 16_777_216.)];
    let prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        groups.clone(),
        roots.clone(),
    )
    .unwrap();
    roots[0].frame = frame(16_777_216.25);
    let changed = prepared.replace_roots(roots.clone()).unwrap();
    assert_eq!(
        changed.output().assembly.instances[0].frame.translation[0],
        0.25
    );
    assert_eq!(
        bytes(changed.output()),
        bytes(&resolve(&base, &groups, &roots).unwrap())
    );
}

#[test]
fn signed_zero_root_edits_match_full_serialization() {
    let base = base();
    let mut groups = definitions();
    groups[0].origin = Frame64::default();
    let mut roots = vec![child("placed", group("inner"), 0.)];
    let prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        groups.clone(),
        roots.clone(),
    )
    .unwrap();
    roots[0].frame.translation = [-0.; 3];
    let fresh = resolve(&base, &groups, &roots).unwrap();
    assert_ne!(bytes(prepared.output()), bytes(&fresh));
    let changed = prepared.replace_roots(roots).unwrap();
    assert_eq!(bytes(changed.output()), bytes(&fresh));
}

#[test]
fn structural_root_edits_fall_back_with_stable_fresh_identities() {
    let base = base();
    let definitions = definitions();
    let prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        definitions.clone(),
        roots(),
    )
    .unwrap();
    let mut reordered = roots();
    reordered.swap(0, 1);
    let mut added = reordered.clone();
    added.push(child("extra", group("inner"), 30.));
    for roots in [
        reordered,
        added,
        vec![],
        vec![child("new", group("inner"), 5.)],
    ] {
        let updated = prepared.replace_roots(roots.clone()).unwrap();
        assert_eq!(
            bytes(updated.output()),
            bytes(&resolve(&base, &definitions, &roots).unwrap())
        );
    }
}

#[test]
fn changed_placement_guards_and_errors_match_full_resolution() {
    let base = base();
    let definitions = definitions();
    let prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        definitions.clone(),
        roots(),
    )
    .unwrap();
    let mut invalid_roots = Vec::new();
    let mut strict = roots();
    strict[0].frame = frame(0.1);
    strict[0].tolerance = Some(0.);
    invalid_roots.push(strict);
    let mut nonfinite = roots();
    nonfinite[0].frame.translation[0] = f64::NAN;
    invalid_roots.push(nonfinite);
    let mut nonrigid = roots();
    nonrigid[0].frame.rotation[0][0] = 2.;
    invalid_roots.push(nonrigid);
    let mut duplicate = roots();
    duplicate[1].path = duplicate[0].path.clone();
    invalid_roots.push(duplicate);
    let mut missing = roots();
    missing[0].source = group("missing");
    invalid_roots.push(missing);
    let mut budget = roots();
    budget.extend((0..1024).map(|i| child(&format!("extra{i}"), group("outer"), 0.)));
    invalid_roots.push(budget);
    for roots in invalid_roots {
        assert_eq!(
            prepared
                .replace_roots(roots.clone())
                .unwrap_err()
                .to_string(),
            resolve(&base, &definitions, &roots)
                .unwrap_err()
                .to_string()
        );
    }
    assert_eq!(
        bytes(prepared.output()),
        bytes(&resolve(&base, &definitions, &roots()).unwrap())
    );
}

#[test]
fn prepared_sources_are_validated_and_external_copies_cannot_change_the_proof() {
    let source = base();
    let proof = assembly::PreparedOutput::new(source.clone()).unwrap();
    let mut altered = proof.output().clone();
    altered
        .parts
        .get_mut("panel")
        .unwrap()
        .mesh
        .vertices
        .values_mut()
        .next()
        .unwrap()[0] = f32::NAN;
    assert!(assembly::PreparedOutput::new(altered).is_err());
    assert_eq!(proof.output(), &source);
    let mut empty_mesh = source.clone();
    empty_mesh.parts.get_mut("panel").unwrap().mesh = PolyMesh::default();
    assert!(assembly::PreparedOutput::new(empty_mesh).is_err());
    let mut missing = source;
    missing.instances[0].part = "missing".into();
    assert!(assembly::PreparedOutput::new(missing).is_err());
}

#[test]
fn changed_world_socket_overflow_is_rechecked_and_empty_staging_is_preserved() {
    let mut base = base();
    base.parts
        .get_mut("panel")
        .unwrap()
        .sockets
        .get_mut("attach")
        .unwrap()
        .translation[0] = f32::MAX;
    let roots = vec![child("left", group("inner"), 0.)];
    let groups = definitions();
    let prepared = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base.clone()).unwrap(),
        groups.clone(),
        roots.clone(),
    )
    .unwrap();
    let mut overflowing = roots;
    overflowing[0].frame = frame(f64::from(f32::MAX));
    assert_eq!(
        prepared
            .replace_roots(overflowing.clone())
            .unwrap_err()
            .to_string(),
        resolve(&base, &groups, &overflowing)
            .unwrap_err()
            .to_string()
    );
    let empty = prepared.replace_roots(vec![]).unwrap();
    validate_output(empty.output()).unwrap();
    assert!(game::assembly_export::glb_subassemblies(empty.output(), &Default::default()).is_err());
    let empty_base = assembly::Output {
        parts: BTreeMap::new(),
        instances: vec![],
    };
    let empty = PreparedHierarchy::new(
        assembly::PreparedOutput::new(empty_base).unwrap(),
        vec![],
        vec![],
    )
    .unwrap();
    validate_output(empty.output()).unwrap();
    let mut group_only = definitions();
    group_only[0].children.clear();
    group_only.pop();
    let staged = PreparedHierarchy::new(
        assembly::PreparedOutput::new(base).unwrap(),
        group_only,
        vec![],
    )
    .unwrap()
    .replace_roots(vec![child("empty", group("inner"), 1.)])
    .unwrap();
    assert_eq!(staged.output().nodes.len(), 1);
    assert!(staged.output().assembly.instances.is_empty());
    validate_output(staged.output()).unwrap();
    assert!(
        game::assembly_export::glb_subassemblies(staged.output(), &Default::default()).is_err()
    );
}
