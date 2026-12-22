//! Configured GPU execution for precise finishing; adapter absence is a test failure.
use mesh_document::{
    precise::{PreciseDocumentV1, PreciseExecutor},
    *,
};
use mesh_model::precise::{self as model_precise, PreciseMeshV1};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn disk(polygons: &[Vec<VertexId>]) -> (Vec<VertexId>, ()) {
    let mut counts = BTreeMap::new();
    for q in polygons {
        for i in 0..q.len() {
            let a = q[i];
            let b = q[(i + 1) % q.len()];
            let pair = if a < b { [a, b] } else { [b, a] };
            counts.entry(pair).or_insert_with(Vec::new).push((a, b));
        }
    }
    let mut next = counts
        .values()
        .filter(|v| v.len() == 1)
        .map(|v| v[0])
        .collect::<BTreeMap<_, _>>();
    let start = *next.keys().next().unwrap();
    let mut v = start;
    let mut out = vec![];
    loop {
        out.push(v);
        v = next.remove(&v).unwrap();
        if v == start {
            break;
        }
    }
    assert!(next.is_empty());
    (out, ())
}
fn fixture() -> (PreciseMeshV1, Vec<FaceId>, boundary_blending_rows::Params) {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} {}\n", 0.01 * (y * y) as f64));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut source.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 9;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] / 4., p[1] / 4.]
            })
            .collect();
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, f.vertices.iter().map(|_| [0.2, 0.3, 0.7, 1.]).collect());
    }
    let mut source = PreciseMeshV1::from(&source);
    for p in source.vertices.values_mut() {
        p[2] += 0.00000000000003;
    }
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let polygons = faces
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (boundary, _) = disk(&polygons);
    // Choose a consecutive two-station row away from the disk corners.
    let interior = source
        .vertices
        .keys()
        .filter(|v| !boundary.contains(v))
        .copied()
        .collect::<BTreeSet<_>>();
    let start = (0..boundary.len())
        .find(|&i| {
            (0..2).all(|j| {
                source
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&boundary[(i + j) % boundary.len()]))
                    .flat_map(|e| e.vertices)
                    .filter(|v| interior.contains(v))
                    .collect::<BTreeSet<_>>()
                    .len()
                    == 1
            })
        })
        .unwrap();
    let mut directions = vec![];
    let mut spacing = vec![];
    for j in 0..2 {
        let v = boundary[(start + j) % boundary.len()];
        let w = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .flat_map(|e| e.vertices)
            .find(|v| interior.contains(v))
            .unwrap();
        let d = sub(source.vertices[&w], source.vertices[&v]);
        directions.push(d);
        spacing.push(dot(d, d).sqrt() * 0.95);
    }
    let p = boundary_blending_rows::Params {
        boundary_anchor: source.vertices[&boundary[0]],
        anchor_tolerance: 1e-5,
        rows: vec![boundary_blending_rows::Row {
            start_station: start,
            directions,
            spacing: vec![spacing.clone(), spacing],
            slope_falloff: 0.5,
        }],
        max_displacement: 0.4,
        max_distance: 0.5,
        max_boundary_angle_radians: 0.3,
        allow_sheet_boundary: true,
    };
    (source, faces, p)
}

struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute_precise(
        &mut self,
        p: &model_precise::PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        model_precise::execute_reference(p).map_err(|e| e.to_string())
    }
}
fn named(name: &str, count: usize) -> program::Target {
    program::Target {
        source: program::Source::Named { name: name.into() },
        entity_kind: EntityKind::Face,
        min_count: count,
        max_count: count,
    }
}
#[test]
fn precise_finishing_private_preview_replay_history_and_native_continuation() {
    let (source, faces, mut params) = fixture();
    let legacy = PolyMesh {
        vertices: source
            .vertices
            .iter()
            .map(|(&v, p)| (v, p.map(|x| x as f32)))
            .collect(),
        faces: source.faces.clone(),
        edges: source.edges.clone(),
        game_attributes: source.game_attributes.clone(),
        next_id: source.next_id,
    };
    params.boundary_anchor = legacy.vertices[&source.faces[&faces[0]].vertices[0]].map(f64::from);
    let content = Content {
        mesh: legacy,
        selections: BTreeMap::from([
            ("patch".into(), Selection::faces(faces.clone())),
            ("sample".into(), Selection::faces([faces[10]])),
        ]),
        outputs: BTreeMap::new(),
        components: BTreeMap::new(),
        program: None,
        game_assets: Default::default(),
        scene_graph: Default::default(),
    };
    let mut doc = PreciseDocumentV1::from_legacy(&content).unwrap();
    let commands = vec![Command::ApplyToTarget {
        target: named("patch", 16),
        operation: SelectionOperation::BoundaryBlendingRows {
            pins: None,
            params: Box::new(params.clone()),
        },
        output_prefix: Some("blend".into()),
    }];
    let before = doc.content().clone();
    let prepared = doc
        .prepare("blend".into(), commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), 0);
    assert_ne!(prepared.preview().mesh.vertices, before.mesh.vertices);
    let preview_content = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    let blended = doc.content().clone();
    assert_eq!(blended, preview_content);
    assert!(
        doc.apply("blend".into(), commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let mut restored = PreciseDocumentV1::from_json(&doc.to_json().unwrap()).unwrap();
    assert_eq!(restored.content(), &blended);
    restored.undo().unwrap();
    assert_eq!(restored.content(), &before);
    restored.redo().unwrap();
    assert_eq!(restored.content(), &blended);
    let sample = mesh_model::subdivision_surface::Sample {
        face: faces[10],
        corner: 0,
        triangle: 0,
        barycentric: [0.2, 0.3, 0.5],
    };
    let target =
        model_precise::fairing::evaluate_samples(&restored.content().mesh, &[sample]).unwrap()[0];
    let op:SelectionOperation=serde_json::from_value(serde_json::json!({"kind":"subdivision_constrained_fair","pins":"blend.vertices.controls","params":{"constraints":{"positions":[{"sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.2,0.3,0.5]},"target":target}],"frames":[],"views":[],"max_angle_radians":0.1,"solver":{"regularization":0.01,"iterations":256,"tolerance":1e-5,"max_displacement":0.5,"max_error":2.}},"bending_weight":1.,"min_bending_reduction":0.}})).unwrap();
    let checkpoint = restored.to_json().unwrap();
    let report = restored.inspect_fairing(&named("patch", 16), &op).unwrap();
    assert!(report.fit.solver.converged);
    assert!(report.bending < report.initial_bending);
    assert_eq!(restored.to_json().unwrap(), checkpoint);
    restored
        .apply(
            "fair".into(),
            vec![Command::ApplyToTarget {
                target: named("patch", 16),
                operation: op,
                output_prefix: Some("fair".into()),
            }],
            &mut Reference,
        )
        .unwrap();
    let finished = restored.content().clone();
    assert_eq!(finished.mesh.faces, source.faces);
    assert_eq!(finished.mesh.game_attributes, source.game_attributes);
    for entity in &blended.outputs["blend.vertices.controls"].entities {
        let EntityRef::Vertex(v) = entity else {
            panic!("expected control vertex")
        };
        assert_eq!(finished.mesh.vertices[v], blended.mesh.vertices[v]);
    }
    let mut bad = params;
    bad.rows.push(bad.rows[0].clone());
    let snapshot = restored.to_json().unwrap();
    assert!(
        restored
            .apply(
                "bad".into(),
                vec![Command::ApplyToTarget {
                    target: named("patch", 16),
                    operation: SelectionOperation::BoundaryBlendingRows {
                        pins: None,
                        params: Box::new(bad)
                    },
                    output_prefix: None
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(restored.to_json().unwrap(), snapshot);
    assert_eq!(
        PreciseDocumentV1::from_json(&restored.to_json().unwrap())
            .unwrap()
            .content(),
        &finished
    );
}
