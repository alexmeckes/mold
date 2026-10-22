use mesh_document::{program::Program, *};
use mesh_model::{surface_attach::*, *};
use serde_json::json;
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<FaceId>) {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [0.2; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let source = m.faces.keys().copied().collect::<Vec<_>>();
    let m = evaluate_reference(
        &plan(
            &m,
            &Operation::LinearArray {
                faces: source.clone(),
                offset: [0., 0., -3.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let target = m
        .faces
        .iter()
        .filter(|(id, f)| {
            !source.contains(id)
                && f.vertices
                    .iter()
                    .all(|v| (m.vertices[v][2] + 2.9).abs() < 1e-5)
        })
        .map(|(id, _)| *id)
        .collect();
    (m, source, target)
}
fn params() -> SurfaceAttachParams {
    SurfaceAttachParams {
        samples: vec![[0., 0., -2.]],
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 2.,
        normal_offset: 0.01,
        anchor: [0., 0., -0.1],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_forward: [1., 0., 0.],
        normal_policy: conform::NormalPolicy::HitTriangle,
        ambiguity: conform::AmbiguityPolicy::Canonical,
        keep_original: false,
    }
}

#[test]
fn program_reprojects_named_target_and_roundtrips() {
    let (m, faces, target) = fixture();
    let mut d = Document::new(m).unwrap();
    d.set_selection(
        "source",
        EntityKind::Face,
        faces.iter().map(|f| f.0).collect(),
    )
    .unwrap();
    d.set_selection(
        "target",
        EntityKind::Face,
        target.iter().map(|f| f.0).collect(),
    )
    .unwrap();
    let mut op = serde_json::to_value(params()).unwrap();
    op["normal_offset"] = json!({"parameter":"clearance"});
    let p:Program=serde_json::from_value(json!({"version":1,"parameters":{"clearance":{"value":0.01,"min":0.001,"max":0.1}},"steps":[{"name":"attach","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":1,"max_count":12},"operation":{"kind":"surface_attach","target_selection":"target_surface.faces","params":op}}}]})).unwrap();
    // Program sources must be semantic: give source a unique material first.
    d.apply(
        "source_material",
        vec![Operation::SetMaterial {
            faces: faces.clone(),
            material: 7,
        }],
        &mut Reference,
    )
    .unwrap();
    let mut value = serde_json::to_value(p).unwrap();
    value["steps"][0]["action"]["target"]["source"]["query"]["material"] = json!(7);
    value["steps"].as_array_mut().unwrap().insert(0,json!({"name":"target_surface","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":6,"max_count":6},"operation":{"kind":"curve_repeat","params":{"path":[[0,0,-3],[0,0,-4]],"distribution":{"Count":{"count":1}},"start_margin":0,"end_margin":0,"anchor":[0,0,-3],"source_forward":[1,0,0],"source_up":[0,0,1],"orientation":"Fixed","keep_original":false}}}}));
    let p = serde_json::from_value(value).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    let before = d.mesh().clone();
    d.apply_commands(
        "clearance",
        vec![Command::SetParameters {
            values: BTreeMap::from([("clearance".into(), 0.03)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(&before, d.mesh());
    let after = d.mesh().clone();
    d.undo().unwrap();
    assert_eq!(d.mesh(), &before);
    d.redo().unwrap();
    assert_eq!(d.mesh(), &after);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap()).unwrap().mesh(),
        &after
    );
}
