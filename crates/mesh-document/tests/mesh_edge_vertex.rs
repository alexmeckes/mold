use mesh_document::*;
use mesh_model::*;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn previews_replay_history_native_and_composite_failure_are_atomic() {
    let mut d = Document::new(plane()).unwrap();
    let edge = *d.mesh().edges.keys().next().unwrap();
    let operation = Operation::SplitEdges {
        edges: vec![edge],
        fractions: vec![0.5],
    };
    let before = d.content().clone();
    let revision = d.revision();
    let preview = d
        .prepare("split", vec![operation.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let split = preview.preview().clone();
    d.commit(preview).unwrap();
    assert_eq!(d.content(), &split);
    assert!(
        d.apply("split", vec![operation.clone()], &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &split
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &split);
    let inserted = *d
        .mesh()
        .vertices
        .keys()
        .find(|v| !before.mesh.vertices.contains_key(v))
        .unwrap();
    let merge = Operation::MergeVertices {
        vertices: vec![inserted],
        target: merge_vertices::Target::Vertex {
            vertex: before.mesh.edges[&edge].vertices[0],
        },
    };
    let merged = d
        .prepare("merge", vec![merge.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &split);
    d.commit(merged).unwrap();
    assert_eq!(d.mesh().faces, before.mesh.faces);
    assert_eq!(d.mesh().vertices, before.mesh.vertices);
    assert!(
        d.apply("merge", vec![merge], &mut Reference)
            .unwrap()
            .replayed
    );
    let checkpoint = d.to_json().unwrap();
    assert_eq!(
        Document::from_json(&checkpoint).unwrap().content(),
        d.content()
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &split);
    d.undo().unwrap();
    let revision = d.revision();
    let content = d.content().clone();
    let bad = Operation::SplitEdges {
        edges: vec![edge],
        fractions: vec![1.],
    };
    assert!(
        d.apply("late-failure", vec![operation, bad], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &content);
    assert_eq!(d.revision(), revision);
}

#[test]
fn named_vertex_target_regenerates_and_enforces_secondary_target_counts() {
    let line = include_str!("../../../docs/examples/edge-split-merge.jsonl")
        .lines()
        .nth(2)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let definition = request["commands"][0]["program"].clone();
    let program: program::Program = serde_json::from_value(definition.clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    assert_eq!(before.mesh.vertices.len(), 5);
    assert_eq!(before.outputs["weld.vertices.merged"].entities.len(), 1);
    d.apply_commands(
        "regenerate",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("cut".into(), 0.25)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.mesh(), &before.mesh);
    assert_eq!(d.mesh().vertices.len(), 5);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let content = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "invalid-cut",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("cut".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &content);
    assert_eq!(d.revision(), revision);
    let mut bad = definition;
    bad["steps"][3]["action"]["operation"]["target"]["target"]["min_count"] = serde_json::json!(2);
    bad["steps"][3]["action"]["operation"]["target"]["target"]["max_count"] = serde_json::json!(2);
    let mut empty = Document::new(PolyMesh::default()).unwrap();
    assert!(
        empty
            .apply_commands(
                "bad-target",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert!(empty.mesh().vertices.is_empty());
}
