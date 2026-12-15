use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "cyclic-cuff-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/cyclic-quad-row/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
// Program regeneration may rekey entities. Match by exact XY and the authored
// lower/support/upper station, then compare oriented topology and bitwise fields.
fn semantic_cuff(mesh: &PolyMesh) -> Value {
    use std::collections::{BTreeMap, BTreeSet};
    let mut keys = BTreeMap::new();
    let mut unique = BTreeSet::new();
    let mut outside = vec![];
    for (&id, p) in &mesh.vertices {
        let level = if p[2] == -1. {
            0
        } else if (0. ..0.15).contains(&p[2]) {
            1
        } else {
            assert!((1. ..=1.5).contains(&p[2]));
            2
        };
        let key = (p[0].to_bits(), p[1].to_bits(), level);
        assert!(
            unique.insert(key),
            "fixture station must identify exactly one vertex"
        );
        keys.insert(id, key);
        if level != 1 {
            outside.push((key, p[2].to_bits()));
        }
    }
    outside.sort();
    let mut faces = BTreeMap::new();
    for (&id, f) in &mesh.faces {
        assert_eq!(f.vertices.len(), 4);
        assert!(f.hole_starts.is_empty());
        assert!(f.hole_names.is_empty());
        let ring = f.vertices.iter().map(|v| keys[v]).collect::<Vec<_>>();
        let start = (0..ring.len())
            .min_by_key(|&i| {
                (0..ring.len())
                    .map(|j| ring[(i + j) % ring.len()])
                    .collect::<Vec<_>>()
            })
            .unwrap();
        let order = (0..ring.len())
            .map(|j| (start + j) % ring.len())
            .collect::<Vec<_>>();
        let key = order.iter().map(|&i| ring[i]).collect::<Vec<_>>();
        let uv0 = order
            .iter()
            .map(|&i| f.corner_uvs[i].map(f32::to_bits))
            .collect::<Vec<_>>();
        let uv1 = mesh.game_attributes.uv1.get(&id).map(|v| {
            order
                .iter()
                .map(|&i| v[i].map(f32::to_bits))
                .collect::<Vec<_>>()
        });
        let colors = mesh.game_attributes.colors.get(&id).map(|v| {
            order
                .iter()
                .map(|&i| v[i].map(f32::to_bits))
                .collect::<Vec<_>>()
        });
        let diagonal = f.quad_diagonal.map(|d| {
            let [a, b] = match d {
                mesh_model::QuadDiagonal::ZeroTwo => [0, 2],
                mesh_model::QuadDiagonal::OneThree => [1, 3],
            };
            let mut pair = [ring[a], ring[b]];
            pair.sort();
            pair
        });
        assert!(faces.insert(key,json!({"material":f.material,"shading":f.shading,"uv0":uv0,"uv1":uv1,"colors":colors,"diagonal":diagonal})).is_none());
    }
    let mut edges = BTreeMap::new();
    for e in mesh.edges.values() {
        let mut key = e.vertices.map(|v| keys[&v]);
        key.sort();
        assert!(edges.insert(key, (e.seam, e.crease.to_bits())).is_none());
    }
    json!({"vertices":unique,"outside":outside,"faces":faces.into_iter().collect::<Vec<_>>(),"edges":edges.into_iter().collect::<Vec<_>>()})
}
#[test]
fn cyclic_cuff_public_program_semantic_outputs_physical_motion_replay_and_parameter_regeneration() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("cuff", vec![command.clone()], &mut Reference)
        .unwrap();
    assert!(
        d.apply_commands("cuff", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    for name in ["$spacing.edges.row", "$spacing.vertices.row"] {
        assert_eq!(d.resolve_selection(name).unwrap().len(), 8);
    }
    assert_eq!(
        d.resolve_selection("$spacing.vertices.pinned")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        d.resolve_selection("$spacing.vertices.moved")
            .unwrap()
            .len(),
        7
    );
    let seam = |d: &Document| {
        d.mesh()
            .vertices
            .values()
            .find(|p| p[0] == 1. && p[1] == 0. && p[2] > 0. && p[2] < 1.)
            .unwrap()[2]
    };
    assert!((f64::from(seam(&d)) - 0.03).abs() < 1e-8);
    let before = d.mesh().clone();
    d.apply_commands(
        "advance",
        vec![
            serde_json::from_value(json!({"command":"set_parameters","values":{"advance":0.08}}))
                .unwrap(),
        ],
        &mut Reference,
    )
    .unwrap();
    assert!((f64::from(seam(&d)) - 0.04).abs() < 1e-8);
    assert_eq!(semantic_cuff(&before), semantic_cuff(d.mesh()));
    let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.mesh(), d.mesh());
    assert_eq!(
        reopened
            .resolve_selection("$spacing.edges.row")
            .unwrap()
            .len(),
        8
    );
}
#[test]
fn cyclic_cuff_rejects_ambiguous_order_and_authored_nonperiodicity_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "cuff",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let mut bads = vec![];
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["cyclic"]["direction_anchor"] =
        json!([-1, 0, 0]);
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["profile"][4]["distance"] =
        json!(0.060000000000000005);
    bads.push(bad); // same f32 as0.06; authored f64 must still reject.
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["rails"]
        .as_array_mut()
        .unwrap()
        .pop();
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["max_distance"] = json!(0);
    bads.push(bad);
    for (i, bad) in bads.into_iter().enumerate() {
        assert!(
            d.apply_commands(
                format!("bad{i}"),
                vec![Command::ReplaceProgram {
                    program: program(bad)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}

#[test]
fn cyclic_scalar_ordering_preserves_authored_f64_at_and_beyond_the_matching_threshold() {
    let tolerance = 2_f64.powi(-26);
    for key in ["seam_anchor", "direction_anchor"] {
        let mut p = fixture();
        let c = &mut p["steps"][1]["action"]["operation"]["params"]["cyclic"];
        c["ordering_tolerance"] = json!(tolerance);
        c[key][0] = json!(1. + tolerance);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "threshold",
            vec![Command::DefineProgram {
                program: program(p.clone()),
            }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        p["steps"][1]["action"]["operation"]["params"]["cyclic"][key][0] =
            json!(f64::from_bits((1. + tolerance).to_bits() + 1));
        assert!(
            d.apply_commands(
                "outside",
                vec![Command::ReplaceProgram {
                    program: program(p)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
