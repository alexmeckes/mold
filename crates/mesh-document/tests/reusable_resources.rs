//! Reusable resource contracts, executed explicitly through the CPU reference executor.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "reusable-resources-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn curve(name: &str, x: f64) -> Value {
    json!({"name":name,"action":{"kind":"define_curve","spans":[{"control_points":[[x,0,0],[x,0,1],[x,0,2],[x,0,{"parameter":"height"}]],"segments":4}]}})
}
fn profile(name: &str, sides: u32) -> Value {
    json!({"name":name,"action":{"kind":"define_profile","outer":{"kind":"regular_polygon","center":[0,0],"radius":{"parameter":"radius"},"sides":sides,"rotation_degrees":0},"holes":[]}})
}
fn sweep(name: &str, curve: &str, profile: &str) -> Value {
    json!({"name":name,"action":{"kind":"sweep_resources","curve":curve,"profile":profile,"spans":[{"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]}],"up":[0,1,0],"capped":true,"material":7}})
}
fn program(steps: Vec<Value>) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":3,"min":0,"max":6},"radius":{"value":0.12500000000000003,"min":0,"max":1}},"steps":steps})).unwrap()
}
fn define(d: &mut Document, p: Program, e: &mut Reference) {
    d.apply_commands("define", vec![Command::DefineProgram { program: p }], e)
        .unwrap();
}
fn update(name: &str, value: f64) -> Vec<Command> {
    vec![Command::SetParameters {
        values: BTreeMap::from([(name.into(), value)]),
    }]
}
fn attributes(m: &PolyMesh) -> Value {
    json!({"faces":m.faces.values().map(|f| json!([f.material,f.shading,f.hole_starts,f.hole_names,f.quad_diagonal])).collect::<Vec<_>>(),"edges":m.edges.values().map(|e| json!([e.seam,e.crease])).collect::<Vec<_>>()})
}
#[test]
fn shared_resources_fan_out_and_recover_without_entity_outputs_for_definitions() {
    let mut offset_profile = profile("hexagon", 6);
    offset_profile["action"]["outer"]["center"] = json!([1, 0]);
    let p = program(vec![
        curve("rail", 0.),
        curve("other", 3.),
        profile("square", 4),
        offset_profile,
        sweep("a", "rail", "square"),
        sweep("b", "rail", "hexagon"),
        sweep("c", "other", "square"),
        json!({"name":"fixed","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[10,0],"size":[1,1]},"holes":[]}}),
        json!({"name":"plate","action":{"kind":"append_profile_resource","profile":"fixed"}}),
    ]);
    let frozen = serde_json::to_value(&p).unwrap()["steps"].clone();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    let commands = vec![Command::DefineProgram { program: p }];
    let before = d.content().clone();
    let preview = d
        .prepare_commands("define", commands.clone(), &mut e)
        .unwrap();
    assert_eq!(d.content(), &before);
    d.commit(preview).unwrap();
    for name in ["rail", "other", "square", "hexagon"] {
        assert!(d.output(&format!("{name}.faces")).is_none());
    }
    for name in ["a", "b", "c"] {
        assert!(
            !d.output(&format!("{name}.faces"))
                .unwrap()
                .entities
                .is_empty()
        );
    }
    let top = |d: &Document, name: &str| {
        d.resolve_faces(&format!("${name}.faces"))
            .unwrap()
            .iter()
            .flat_map(|f| d.mesh().faces[f].vertices.iter())
            .map(|v| d.mesh().vertices[v][2])
            .fold(f32::NEG_INFINITY, f32::max)
    };
    for name in ["a", "b", "c"] {
        assert_eq!(top(&d, name), 3.);
    }
    let original = d.content().clone();
    let calls = e.calls;
    assert!(
        d.apply_commands("define", commands, &mut e)
            .unwrap()
            .replayed
    );
    assert_eq!(e.calls, calls);
    d.apply_commands("height", update("height", 4.), &mut e)
        .unwrap();
    for name in ["a", "b", "c"] {
        assert_eq!(top(&d, name), 4.);
    }
    let changed = d.content().clone();
    assert_ne!(changed.mesh, original.mesh);
    for (lo, hi) in [(-1., 1.), (2., 4.)] {
        let top = |m: &PolyMesh| {
            m.vertices
                .values()
                .filter(|v| v[0] > lo && v[0] < hi)
                .map(|v| v[2])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert_eq!(top(&original.mesh), 3.);
        assert_eq!(top(&changed.mesh), 4.);
    }
    assert_eq!(attributes(&original.mesh), attributes(&changed.mesh));
    let width = |d: &Document, name: &str| {
        let xs = d
            .resolve_faces(&format!("${name}.faces"))
            .unwrap()
            .iter()
            .flat_map(|f| d.mesh().faces[f].vertices.iter())
            .map(|v| d.mesh().vertices[v][0])
            .collect::<Vec<_>>();
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
            - xs.iter().copied().fold(f32::INFINITY, f32::min)
    };
    let widths = ["a", "b", "c"].map(|name| width(&d, name));
    d.apply_commands("radius", update("radius", 0.2), &mut e)
        .unwrap();
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        assert!(width(&d, name) > widths[i]);
    }
    let resized = d.content().clone();
    assert_ne!(resized.mesh, changed.mesh);
    let fixed_positions = |m: &PolyMesh| {
        m.vertices
            .iter()
            .filter(|(_, p)| p[0] > 9.)
            .map(|(_, p)| *p)
            .collect::<Vec<_>>()
    };
    assert_eq!(fixed_positions(&original.mesh).len(), 4);
    assert_eq!(
        fixed_positions(&original.mesh),
        fixed_positions(&resized.mesh)
    );
    assert_eq!(attributes(&original.mesh), attributes(&resized.mesh));
    let revision = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands("invalid", update("radius", 0.), &mut e)
            .is_err()
    );
    assert_eq!(d.content(), &resized);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    d.undo().unwrap();
    assert_eq!(d.content(), &changed);
    d.redo().unwrap();
    assert_eq!(d.content(), &resized);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        let mut loaded = Document::from_json(&text).unwrap();
        assert_eq!(loaded.content(), &resized);
        assert_eq!(
            serde_json::to_value(&loaded.content().program.as_ref().unwrap().definition).unwrap()["steps"],
            frozen
        );
        loaded
            .apply_commands("restored-edit", update("height", 5.), &mut e)
            .unwrap();
        assert_ne!(loaded.mesh(), &resized.mesh);
    }
}
#[test]
fn missing_wrong_kind_forward_and_invalid_unused_resources_are_atomic() {
    let mut wrong_count = sweep("s", "c", "p");
    wrong_count["action"]["spans"] = json!([]);
    let cases = vec![
        vec![curve("c", 0.), profile("p", 4), wrong_count],
        vec![profile("p", 4), sweep("s", "missing", "p")],
        vec![curve("c", 0.), profile("p", 4), sweep("s", "p", "c")],
        vec![sweep("s", "c", "p"), curve("c", 0.), profile("p", 4)],
        vec![profile("unused", 2)],
        vec![json!({"name":"unused","action":{"kind":"define_curve","spans":[]}})],
    ];
    for (i, steps) in cases.into_iter().enumerate() {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        let history = d.history();
        let result = d.apply_commands(
            format!("invalid-{i}"),
            vec![Command::DefineProgram {
                program: program(steps),
            }],
            &mut Reference::default(),
        );
        assert!(result.is_err(), "case {i}");
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        assert_eq!(d.history(), history);
    }
}
#[test]
fn body_resources_are_lexical_and_cannot_leak_or_be_mesh_targets() {
    let local = vec![curve("c", 0.), profile("p", 4), sweep("s", "c", "p")];
    let body = json!({"name":"body","action":{"kind":"body","steps":local}});
    let mut d = Document::new(PolyMesh::default()).unwrap();
    define(
        &mut d,
        program(vec![body.clone()]),
        &mut Reference::default(),
    );
    for tail in [
        sweep("leak", "c", "p"),
        json!({"name":"edit","action":{"kind":"edit","target":{"source":{"kind":"output","step":"resource","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"set_material","material":2}}}),
    ] {
        let p = program(vec![profile("resource", 4), body.clone(), tail]);
        let before = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid-scope",
                vec![Command::DefineProgram { program: p }],
                &mut Reference::default()
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn curve_inspection_preserves_authored_f64_and_definitions_allocate_no_entities() {
    let mut p = program(vec![curve("rail", 0.), profile("section", 4)]);
    let authored = 3.0000000000000004;
    p.set_parameters(&BTreeMap::from([("height".into(), authored)]))
        .unwrap();
    let report = p.inspect_curve("rail").unwrap();
    assert_eq!(report.samples.len(), 5);
    assert_eq!(
        report.samples.last().unwrap().position[2].to_bits(),
        authored.to_bits()
    );
    assert_eq!(report.sampled_length.to_bits(), authored.to_bits());
    assert!(p.inspect_curve("section").is_err());
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mesh = d.mesh().clone();
    define(&mut d, p, &mut Reference::default());
    assert_eq!(d.mesh(), &mesh);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    let restored = loaded
        .content()
        .program
        .as_ref()
        .unwrap()
        .definition
        .inspect_curve("rail")
        .unwrap();
    assert_eq!(report, restored);
}
#[test]
fn authored_shape_join_mismatch_is_rejected_before_f32_rounding() {
    let mut c = curve("c", 0.);
    c["action"]["spans"]
        .as_array_mut()
        .unwrap()
        .push(json!({"control_points":[[0,0,3],[0,0,4],[0,0,5],[0,0,6]],"segments":4}));
    let mut s = sweep("s", "c", "p");
    let shape = s["action"]["spans"][0].clone();
    s["action"]["spans"].as_array_mut().unwrap().push(shape);
    s["action"]["spans"][0]["scale"][3][0] = json!(1.0000000000000002);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "join",
            vec![Command::DefineProgram {
                program: program(vec![c, profile("p", 4), s])
            }],
            &mut Reference::default()
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
}
