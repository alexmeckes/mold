//! Connection envelopes, immutable feature domains and precise native recovery.
use super::*;
use crate::precise_features::{Action, Feature, FeatureOperation, ParameterEdit};
use serde_json::{Value, json};
struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "connection-test-reference"
    }
    fn execute_precise(
        &mut self,
        plan: &PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(plan).map_err(|e| e.to_string())
    }
}
fn document() -> PreciseDocumentV1 {
    PreciseDocumentV1::from_legacy(Document::new(PolyMesh::default()).unwrap().content()).unwrap()
}
fn named(name: &str, kind: EntityKind) -> program::Target {
    program::Target {
        source: program::Source::Named { name: name.into() },
        entity_kind: kind,
        min_count: 1,
        max_count: 256,
    }
}
fn feature(name: &str, target: Option<program::Target>, operation: Value) -> Feature {
    Feature {
        name: name.into(),
        target,
        operation: serde_json::from_value(operation).unwrap(),
    }
}
fn tube(name: &str, start: f64, end: f64) -> Feature {
    feature(
        name,
        None,
        json!({"operation":"profile_sweep","source":{
        "outer":[[-2.,-2.],[2.,-2.],[2.,2.],[-2.,2.]],
        "holes":[{"name":"bore","points":[[-1.,-1.],[-1.,1.],[1.,1.],[1.,-1.]]}],
        "material":7,"shading":"flat","uv1":true,"colors":vec![[0.2,0.4,0.8,1.];8]
    },"params":{"path":[[0.,0.,start],[0.,0.,end]],"up":[0.,1.,0.],"cap_ends":true}}),
    )
}
fn uncap(name: &str, target: &str) -> Feature {
    feature(
        name,
        Some(named(target, EntityKind::Face)),
        json!({"operation":"open_boundary","params":{}}),
    )
}
fn define(features: Vec<Feature>) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::Define { features },
    }]
}
fn pair_params() -> Value {
    json!({"first_anchors":[[-2.,-2.,2.],[-1.,-1.,2.]],"second_anchors":[[-2.,-2.,2.125],[-1.,-1.,2.125]],"seam_offsets":[0,0],"material":7,"shading":"flat"})
}
fn joined(stitch: bool) -> Vec<Feature> {
    let mut features = vec![
        tube("first", 0., 2.),
        tube("second", 2.125, 4.125),
        uncap("first_open", "first.end_cap"),
        uncap("second_open", "second.start_cap"),
    ];
    let mut params = pair_params();
    let kind = if stitch {
        params.as_object_mut().unwrap().remove("material");
        params.as_object_mut().unwrap().remove("shading");
        params["placement"] = json!("first");
        params["max_displacement"] = json!(0.125);
        "stitch_loops"
    } else {
        "bridge_loops"
    };
    features.push(feature("join",Some(named("first.edges.end",EntityKind::Edge)),json!({"operation":kind,"second":named("second.edges.start",EntityKind::Edge),"params":params})));
    features
}
fn rechecksum(v: &mut Value) {
    let state: State = serde_json::from_value(v["payload"].clone()).unwrap();
    v["checksum"] = digest(&state).unwrap().into();
}
fn closed(mesh: &PreciseMeshV1) {
    let mut incidence = BTreeMap::new();
    for face in mesh.faces.values() {
        for (a, b) in face.boundary_corner_pairs().unwrap() {
            let mut key = [face.vertices[a], face.vertices[b]];
            key.sort();
            *incidence.entry(key).or_insert(0usize) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
}
#[test]
fn precise_connection_hollow_bridge_and_stitch_recovery() {
    for stitch in [false, true] {
        let mut d = document();
        let commands = define(joined(stitch));
        let original = d.content().clone();
        let preview = d
            .prepare("preview".into(), commands.clone(), &mut Reference)
            .unwrap();
        closed(&preview.preview().mesh);
        assert!(exact(d.content(), &original));
        drop(preview);
        let receipt = d
            .apply("define".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(
            receipt
                .provenance
                .iter()
                .all(|p| p.backend == "connection-test-reference")
        );
        closed(&d.content().mesh);
        assert!(
            d.apply("define".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let expanded = d.content().feature_stack.as_ref().unwrap().commands();
        let mut direct = document();
        direct
            .apply("direct".into(), expanded.clone(), &mut Reference)
            .unwrap();
        closed(&direct.content().mesh);
        assert_eq!(
            direct.content().mesh.faces.len(),
            d.content().mesh.faces.len()
        );
        let mut ordinary = Document::new(PolyMesh::default()).unwrap();
        assert!(
            ordinary
                .apply_commands("ordinary", expanded.clone(), &mut crate::MetadataExecutor)
                .is_err()
        );
        assert!(
            d.apply("live-direct".into(), expanded, &mut Reference)
                .is_err()
        );
        let content = d.content().clone();
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_connections_v1"));
        let mut loaded = PreciseDocumentV1::from_json(&native).unwrap();
        assert!(exact(loaded.content(), &content));
        loaded.undo().unwrap();
        assert!(loaded.content().mesh.faces.is_empty());
        let undone = loaded.to_json().unwrap();
        assert!(undone.contains("precise_connections_v1"));
        assert!(PreciseDocumentV1::from_json(&undone).is_ok());
        loaded.redo().unwrap();
        assert!(exact(loaded.content(), &content));
        loaded.undo().unwrap();
        loaded
            .apply(
                "branch".into(),
                vec![Command::SetSelection {
                    name: "empty".into(),
                    selection: Selection::default(),
                }],
                &mut Reference,
            )
            .unwrap();
        assert!(!loaded.can_redo());
        assert!(loaded.to_json().unwrap().contains("precise_connections_v1"));
        assert!(PreciseDocumentV1::from_json(&loaded.to_json().unwrap()).is_ok());
    }
}
#[test]
fn precise_connection_invalid_correspondence_target_and_motion_are_atomic() {
    for stitch in [false, true] {
        for mutation in 0..5 {
            let mut features = joined(stitch);
            let op = &mut features.last_mut().unwrap().operation;
            let mut value = serde_json::to_value(&op).unwrap();
            match mutation {
                0 => value["params"]["second_anchors"][0] = json!([99., 99., 99.]),
                1 => value["params"]["seam_offsets"] = json!([128, 0]),
                2 => value["second"]["max_count"] = json!(1),
                3 => {
                    if stitch {
                        value["params"]["max_displacement"] = json!(0.01);
                    } else {
                        value["params"]["second_anchors"] = json!([]);
                    }
                }
                _ => value["second"]["entity_kind"] = json!("face"),
            }
            *op = serde_json::from_value(value).unwrap();
            let mut d = document();
            let original = d.content().clone();
            assert!(
                d.apply("invalid".into(), define(features), &mut Reference)
                    .is_err(),
                "stitch={stitch} mutation={mutation}"
            );
            assert_eq!(d.revision(), 0);
            assert!(exact(d.content(), &original));
        }
    }
}
#[test]
fn precise_connection_native_rejects_forged_sources_targets_and_capabilities() {
    let mut d = document();
    d.apply("define".into(), define(joined(false)), &mut Reference)
        .unwrap();
    let original: Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for mutation in 0..5 {
        let mut forged = original.clone();
        match mutation {
            0 => {
                let caps = forged["payload"]["required_capabilities"]
                    .as_array_mut()
                    .unwrap();
                caps.retain(|c| c != "precise_connections_v1");
            }
            1 => forged["payload"]["required_capabilities"] = json!(["unknown"]),
            2 => {
                forged["payload"]["content"]["feature_stack"]["features"][0]["operation"]["source"]
                    ["outer"][0][0] = json!(-3.)
            }
            3 => {
                forged["payload"]["content"]["feature_stack"]["features"][4]["operation"]["second"]
                    ["source"]["name"] = json!("first.edges.start")
            }
            _ => {
                forged["payload"]["requests"]["define"]["commands"][0]["action"]["features"][4]["operation"]
                    ["params"]["seam_offsets"] = json!([1, 0])
            }
        }
        rechecksum(&mut forged);
        assert!(
            PreciseDocumentV1::from_json(&forged.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
}
fn resampled_cap_features(count: u32) -> Vec<Feature> {
    let mut body = tube("body", 0., 2.);
    let FeatureOperation::ProfileSweep { source, .. } = &mut body.operation else {
        unreachable!()
    };
    source.outer = (0..8)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 8.;
            [2. * a.cos(), 2. * a.sin()]
        })
        .collect();
    source.holes[0].points = (0..8)
        .map(|i| {
            let a = -std::f64::consts::TAU * i as f64 / 8.;
            [a.cos(), a.sin()]
        })
        .collect();
    source.colors = Some(vec![[0.2, 0.4, 0.8, 1.]; 16]);
    let anchors = json!([[2., 0., 2.], [1., 0., 2.]]);
    let cap_target = program::Target {
        source: program::Source::Union {
            targets: vec![
                named("refine.edges.loop_0", EntityKind::Edge),
                named("refine.edges.loop_1", EntityKind::Edge),
            ],
        },
        entity_kind: EntityKind::Edge,
        min_count: 1,
        max_count: 256,
    };
    vec![
        body,
        uncap("opened", "body.end_cap"),
        feature(
            "refine",
            Some(named("body.edges.end", EntityKind::Edge)),
            json!({"operation":"resample_boundary","params":{"anchors":anchors,"count":count}}),
        ),
        feature(
            "cap",
            Some(cap_target),
            json!({"operation":"cap_boundary","params":{"anchors":anchors,"material":7,"shading":"flat"}}),
        ),
    ]
}
#[test]
fn precise_connection_resample_cap_parameter_cycle_and_batch_domain_guards() {
    let mut d = document();
    d.apply(
        "define".into(),
        define(resampled_cap_features(16)),
        &mut Reference,
    )
    .unwrap();
    closed(&d.content().mesh);
    let original = d.content().clone();
    for (name, count) in [("changed", 24), ("returned", 16)] {
        let params = json!({"anchors":[[2.,0.,2.],[1.,0.,2.]],"count":count});
        let edit: ParameterEdit = serde_json::from_value(
            json!({"action":"edit_resample_boundary","name":"refine","params":params}),
        )
        .unwrap();
        d.apply(
            name.into(),
            vec![Command::PreciseFeatureStack {
                action: Action::EditBatch { edits: vec![edit] },
            }],
            &mut Reference,
        )
        .unwrap();
        closed(&d.content().mesh);
        assert_eq!(
            d.content().outputs["refine.vertices.loop_0"].entities.len(),
            count as usize
        );
        assert_eq!(
            d.content().outputs["refine.vertices.loop_1"].entities.len(),
            count as usize
        );
    }
    let positions = |c: &PreciseContentV1| {
        let mut p = c.mesh.vertices.values().copied().collect::<Vec<_>>();
        p.sort_by(|a, b| {
            a[0].total_cmp(&b[0])
                .then(a[1].total_cmp(&b[1]))
                .then(a[2].total_cmp(&b[2]))
        });
        p
    };
    assert_eq!(positions(d.content()), positions(&original));
    let current = d.content().clone();
    for (id, params) in [
        (
            "fractional",
            json!({"anchors":[[2.,0.,2.],[1.,0.,2.]],"count":17}),
        ),
        ("domain", json!({"anchors":[[2.,0.,2.]],"count":16})),
    ] {
        let action: Action = serde_json::from_value(
            json!({"action":"edit_resample_boundary","name":"refine","params":params}),
        )
        .unwrap();
        assert!(
            d.apply(
                id.into(),
                vec![Command::PreciseFeatureStack { action }],
                &mut Reference
            )
            .is_err()
        );
        assert!(exact(d.content(), &current));
    }
    // Connection edits cannot change an immutable source target or operation kind.
    let action: Action = serde_json::from_value(
        json!({"action":"edit_bridge_loops","name":"refine","params":pair_params()}),
    )
    .unwrap();
    assert!(
        d.apply(
            "wrong-kind".into(),
            vec![Command::PreciseFeatureStack { action }],
            &mut Reference
        )
        .is_err()
    );
    assert!(exact(d.content(), &current));
    let native = d.to_json().unwrap();
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
}

#[test]
fn precise_connection_checkpoint_encoding_preserves_full_state_and_byte_bound() {
    assert_eq!(MAX_FILE_BYTES, 64 * 1024 * 1024);
    let mut old = document();
    let FeatureOperation::ProfileSweep { source, params } = tube("old", 0., 2.).operation else {
        unreachable!()
    };
    old.apply(
        "historical-constructor".into(),
        vec![Command::PreciseProfileSweep {
            source,
            params,
            output_prefix: Some("old".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let old_native = old.to_json().unwrap();
    assert_eq!(
        PreciseDocumentV1::from_json(&old_native)
            .unwrap()
            .to_json()
            .unwrap(),
        old_native
    );
    let old_envelope: Envelope = serde_json::from_str(&old_native).unwrap();
    let old_compact = serde_json::to_string(&old_envelope).unwrap();
    assert!(old_compact.len() < old_native.len());
    assert!(encode_checkpoint(&old_envelope, old_compact.len() as u64).is_err());
    let mut d = document();
    let commands = define(joined(false));
    d.apply("define".into(), commands.clone(), &mut Reference)
        .unwrap();
    let native = d.to_json().unwrap();
    let envelope: Envelope = serde_json::from_str(&native).unwrap();
    let compact = serde_json::to_string(&envelope).unwrap();
    assert!(compact.len() < native.len());
    let encoded = encode_checkpoint(&envelope, compact.len() as u64).unwrap();
    assert_eq!(encoded, compact);
    assert!(encode_checkpoint(&envelope, compact.len() as u64 - 1).is_err());
    let mut loaded = PreciseDocumentV1::from_json(&encoded).unwrap();
    assert!(exact(&loaded.state, &d.state));
    assert!(
        loaded
            .apply("define".into(), commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let result = loaded.content().clone();
    loaded.undo().unwrap();
    loaded.redo().unwrap();
    assert!(exact(loaded.content(), &result));
    let saved = loaded.to_json().unwrap();
    let reopened = PreciseDocumentV1::from_json(&saved).unwrap();
    assert!(exact(&reopened.state, &loaded.state));
}

#[test]
fn precise_connection_native_rejects_forged_or_removed_stitch_motion_certificate() {
    let mut d = document();
    d.apply("define".into(), define(joined(true)), &mut Reference)
        .unwrap();
    let original: Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    fn mutate_entry(entry: &mut Value, mutation: usize) {
        let checks = entry["plans"].as_array_mut().unwrap().last_mut().unwrap()["geometry_checks"]
            .as_array_mut()
            .unwrap();
        assert!(checks.iter().any(|check| check["kind"] == "stitch_motion"));
        if mutation == 0 {
            checks.retain(|check| check["kind"] != "stitch_motion");
            return;
        }
        let check = &mut checks
            .iter_mut()
            .find(|check| check["kind"] == "stitch_motion")
            .unwrap()["check"];
        match mutation {
            1 => check["max_displacement"] = json!(0.25),
            2 => check["pairs"][0]["first"][2] = json!(2.01),
            3 => check["pairs"][0]["second"][2] = json!(2.126),
            4 => {
                let kept = check["pairs"][0]["kept"].clone();
                check["pairs"][0]["removed"] = kept;
            }
            _ => check["pairs"].as_array_mut().unwrap().clear(),
        }
    }
    for mutation in 0..6 {
        let mut forged = original.clone();
        // Keep retained history and request registry synchronized, so rejection
        // depends on validating/replaying the actual certificate and source.
        mutate_entry(&mut forged["payload"]["history"][0], mutation);
        mutate_entry(&mut forged["payload"]["requests"]["define"], mutation);
        rechecksum(&mut forged);
        assert!(
            PreciseDocumentV1::from_json(&forged.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
    // The same certificate/capability must remain recoverable on an undone
    // branch, even before any stitched content is current.
    d.undo().unwrap();
    let native = d.to_json().unwrap();
    assert!(native.contains("stitch_motion"));
    assert!(native.contains("precise_connections_v1"));
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
}
