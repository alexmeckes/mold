//! Independent curved finite-frame publication, native recovery and CC1 audit.
use mesh_document::{
    precise::{PreciseDocumentV1, PreciseExecutor},
    *,
};
use mesh_model::{
    precise::{self, PreciseMeshV1},
    *,
};
use std::collections::BTreeMap;

struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute_precise(
        &mut self,
        p: &precise::PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(p).map_err(|e| e.to_string())
    }
}
fn unit(p: [f64; 3]) -> [f64; 3] {
    let n = p.iter().map(|x| x * x).sum::<f64>().sqrt();
    p.map(|x| x / n)
}
fn target() -> program::Target {
    program::Target {
        source: program::Source::Named {
            name: "patch".into(),
        },
        entity_kind: EntityKind::Face,
        min_count: 64,
        max_count: 64,
    }
}
fn fixture() -> Content {
    let mut text = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    // Binary rational curvature keeps every imported source coordinate exact.
    for p in mesh.vertices.values_mut() {
        p[2] = (p[0] * p[0] + p[1] * p[1]) / 64.;
    }
    for (&id, f) in &mut mesh.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 17;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; 4]);
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    Content {
        mesh,
        selections: BTreeMap::from([
            ("patch".into(), Selection::faces(faces.clone())),
            ("sample".into(), Selection::faces([faces[27]])),
        ]),
        outputs: BTreeMap::new(),
        components: BTreeMap::new(),
        program: None,
        game_assets: Default::default(),
        scene_graph: Default::default(),
    }
}
fn operation() -> SelectionOperation {
    let curvature = 5. / 256.;
    let normal = unit([1.5 * curvature, 1.5 * curvature, 1.]);
    let tangent = unit([1., 0., -1.5 * curvature]);
    serde_json::from_value(serde_json::json!({"kind":"subdivision_surface_fit","pins":null,"params":{
        "frame_mode":"orientation","bending_weight":0.,"constraints":{
            "positions":[{"sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.,0.,1.]},"target":[-0.5,-0.5,curvature]}],
            "frames":[{"sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.,0.,1.]},"normal":normal,"tangent":tangent,"center":[-0.5,-0.5,curvature]}],
            "views":[],"max_angle_radians":0.002,
            "solver":{"regularization":0.001,"iterations":256,"tolerance":0.00001,"max_displacement":0.1,"max_error":0.001}
        }}})).unwrap()
}
fn command() -> Command {
    Command::ApplyToTarget {
        target: target(),
        operation: operation(),
        output_prefix: Some("oriented".into()),
    }
}
fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn curved_orientation_document_recovery_preserves_fields_and_cc1_authored_center() {
    let mut doc = PreciseDocumentV1::from_legacy(&fixture()).unwrap();
    let before = doc.content().clone();
    let sample_face = match before.selections["sample"].entities[0] {
        EntityRef::Face(f) => f,
        _ => panic!("face selection"),
    };
    let sample = subdivision_surface::Sample {
        face: sample_face,
        corner: 0,
        triangle: 0,
        barycentric: [0., 0., 1.],
    };
    let source_sample =
        precise::fairing::evaluate_samples(&before.mesh, std::slice::from_ref(&sample)).unwrap()[0];
    assert_eq!(source_sample, [-0.5, -0.5, 1. / 64.]);
    let report = doc.inspect_surface_fit(&target(), &operation()).unwrap();
    assert!(report.fit.solver.max_displacement > 0.);
    assert!(report.fit.normal_max_angle_radians <= 0.002);
    assert!(report.fit.tangent_max_angle_radians <= 0.002);
    let prepared = doc
        .prepare("curved".into(), vec![command()], &mut Reference)
        .unwrap();
    assert_eq!(bytes(doc.content()), bytes(&before));
    let preview = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(bytes(doc.content()), bytes(&preview));
    assert!(
        doc.apply("curved".into(), vec![command()], &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(bytes(&preview.mesh.faces), bytes(&before.mesh.faces));
    assert_eq!(bytes(&preview.mesh.edges), bytes(&before.mesh.edges));
    assert_eq!(
        bytes(&preview.mesh.game_attributes),
        bytes(&before.mesh.game_attributes)
    );
    for (v, p) in &before.mesh.vertices {
        if p[0].abs() == 4. || p[1].abs() == 4. {
            assert_eq!(
                preview.mesh.vertices[v].map(f64::to_bits),
                p.map(f64::to_bits)
            );
        }
    }
    let expected = [-0.5, -0.5, 5. / 256.];
    let actual = precise::fairing::evaluate_samples(&preview.mesh, std::slice::from_ref(&sample))
        .unwrap()[0];
    let distance = |a: [f64; 3], b: [f64; 3]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    assert!(distance(actual, expected) <= 0.001);
    assert!(distance(actual, source_sample) > 0.001);
    doc.undo().unwrap();
    assert_eq!(bytes(doc.content()), bytes(&before));
    doc.redo().unwrap();
    assert_eq!(bytes(doc.content()), bytes(&preview));
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "orientation-native-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&output).unwrap();
    let path = output.join("curved.native.json");
    std::fs::write(&path, doc.to_json().unwrap()).unwrap();
    let mut recovered =
        PreciseDocumentV1::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(bytes(recovered.content()), bytes(&preview));
    assert_eq!(recovered.resolve(&target()).unwrap().entities.len(), 64);
    recovered
        .apply(
            "one-cc-pass".into(),
            vec![Command::ApplyToTarget {
                target: target(),
                operation: SelectionOperation::Subdivide {},
                output_prefix: Some("cc1".into()),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(recovered.content().mesh.faces.len(), 256);
    // The face-point address is a vertex after exactly one CC pass. Compare its
    // independent authored value directly against all decoded CC1 positions.
    assert!(
        recovered
            .content()
            .mesh
            .vertices
            .values()
            .any(|&p| distance(p, expected) <= 0.001)
    );
    assert!(
        recovered
            .content()
            .mesh
            .vertices
            .values()
            .any(|&p| distance(p, actual) <= 1e-14)
    );
    let reopened = PreciseDocumentV1::from_json(&recovered.to_json().unwrap()).unwrap();
    assert_eq!(bytes(reopened.content()), bytes(recovered.content()));
}
