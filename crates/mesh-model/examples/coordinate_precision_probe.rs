//! Isolated storage experiment: does not create an OperationPlan or publish geometry.
//! Input: one uncompressed frozen PolyMesh JSON; output: complete shell target catalog.
#[path = "coordinate_precision/candidate.rs"]
mod candidate;
#[path = "coordinate_precision/catalog.rs"]
mod catalog;
use mesh_model::{PolyMesh, VertexId, face_triangles};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type P = [f64; 3];
type TargetBits = ([u64; 3], [u64; 3], [u32; 3], [u64; 3], [u32; 3]);
fn sub(a: P, b: P) -> P {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: P, b: P) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn length(a: P) -> f64 {
    dot(a, a).sqrt()
}
fn normal(p: [P; 3]) -> P {
    let a = sub(p[1], p[0]);
    let b = sub(p[2], p[0]);
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn feature(p: [P; 3]) -> f64 {
    length(normal(p))
        / length(sub(p[1], p[0]))
            .max(length(sub(p[2], p[0])))
            .max(length(sub(p[2], p[1])))
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Local {
    origin: P,
    offset: [f32; 3],
}
impl Local {
    fn encode(p: P, origin: P) -> Self {
        Self {
            origin,
            offset: sub(p, origin).map(|x| x as f32),
        }
    }
    fn decode(&self) -> P {
        std::array::from_fn(|k| self.origin[k] + f64::from(self.offset[k]))
    }
}
fn error(a: P, b: P) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0., f64::max)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: coordinate_precision_probe mesh.json | --targets catalog.json")?;
    if path == "--targets" {
        return catalog::run(&std::env::args().nth(2).ok_or("missing catalog")?);
    }
    let source: PolyMesh = serde_json::from_slice(&std::fs::read(path)?)?;
    let original = serde_json::to_value(&source)?;
    let mut sums = BTreeMap::<VertexId, (P, f64, u32)>::new();
    let mut local = BTreeMap::<VertexId, f64>::new();
    let mut triangles = Vec::new();
    let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for face in source.faces.values() {
        for (i, j) in face.boundary_corner_pairs()? {
            let pair = [face.vertices[i], face.vertices[j]];
            let mut key = pair;
            key.sort();
            edges.entry(key).or_default().push(pair);
        }
        for tri in face_triangles(&source, face)? {
            let ids = tri.map(|i| face.vertices[i]);
            let p = ids.map(|v| source.vertices[&v].map(f64::from));
            let n = normal(p);
            let cell = feature(p);
            for v in ids {
                let entry = sums.entry(v).or_insert(([0.; 3], 0., 0));
                for (k, x) in n.iter().enumerate() {
                    entry.0[k] += x;
                }
                entry.1 += length(n);
                entry.2 += 1;
                local
                    .entry(v)
                    .and_modify(|x| *x = x.min(cell))
                    .or_insert(cell);
            }
            triangles.push(ids);
        }
    }
    let mut positions = BTreeMap::new();
    let mut conditioning = Vec::new();
    for (&v, &(sum, total, count)) in &sums {
        let norm = length(sum);
        let cancellation = (64. * f64::EPSILON * (f64::from(count) + 1.) / 1e-6).max(1e-8);
        if norm <= total * cancellation || !norm.is_finite() || total == 0. {
            conditioning.push(v.0);
        }
        let n = sum.map(|x| x / norm);
        let p = source.vertices[&v].map(f64::from);
        positions.insert(
            v,
            [0.5, -0.5].map(|factor| std::array::from_fn(|k| p[k] + n[k] * 0.0625 * factor)),
        );
        *local.get_mut(&v).unwrap() = local[&v].min(0.0625);
    }
    let mut orientation_failures = 0;
    for &tri in &triangles {
        let old = normal(tri.map(|v| source.vertices[&v].map(f64::from)));
        for side in [0, 1] {
            let p = tri.map(|v| positions[&v][side]);
            let n = normal(p);
            if dot(old, n) <= length(old) * length(n) * 1e-8 {
                orientation_failures += 1;
            }
            let cell = feature(p);
            for v in tri {
                *local.get_mut(&v).unwrap() = local[&v].min(cell);
            }
        }
    }
    for pair in edges.values().filter(|p| p.len() == 1).map(|p| p[0]) {
        let [a, b] = pair;
        let p = [
            positions[&b][0],
            positions[&a][0],
            positions[&a][1],
            positions[&b][1],
        ];
        let cell = feature([p[0], p[1], p[2]]).min(feature([p[0], p[2], p[3]]));
        for v in [a, b] {
            *local.get_mut(&v).unwrap() = local[&v].min(cell);
        }
    }
    let first = source
        .vertices
        .values()
        .next()
        .ok_or("empty source")?
        .map(f64::from);
    let source_anchor_records: Vec<Local> = source
        .vertices
        .values()
        .map(|p| {
            let exact = p.map(f64::from);
            Local::encode(exact, exact)
        })
        .collect();
    let source_roundtrip: Vec<Local> =
        serde_json::from_slice(&serde_json::to_vec(&source_anchor_records)?)?;
    assert!(source_anchor_records == source_roundtrip);
    for (p, record) in source.vertices.values().zip(&source_roundtrip) {
        assert_eq!(p.map(f64::from), record.decode());
    }
    let mut targets = Vec::new();
    let mut scenarios = Vec::new();
    for translation in [0., 1024., 1e6] {
        let mut failures = [0usize; 4];
        let mut worst = [0f64; 4];
        let mut operand_failures = 0;
        for (&v, skins) in &positions {
            let cell = local[&v];
            let bound = cell * 2e-6;
            let anchor = source.vertices[&v].map(|x| f64::from(x) + translation);
            let object_origin = first.map(|x| x + translation);
            if anchor.iter().any(|x| x.abs() > cell * 1e8) {
                operand_failures += 1;
            }
            for (side, &p0) in skins.iter().enumerate() {
                let p = p0.map(|x| x + translation);
                let object = Local::encode(p, object_origin);
                let residual = Local::encode(p, anchor);
                let decimal_encoded = serde_json::to_vec(&(p, object.clone(), residual.clone()))?;
                let decimal_decoded: (P, Local, Local) = serde_json::from_slice(&decimal_encoded)?;
                assert!(decimal_decoded == (p, object.clone(), residual.clone()));
                let exact = (
                    p.map(f64::to_bits),
                    object.origin.map(f64::to_bits),
                    object.offset.map(f32::to_bits),
                    residual.origin.map(f64::to_bits),
                    residual.offset.map(f32::to_bits),
                );
                let encoded = serde_json::to_vec(&exact)?;
                let persisted: TargetBits = serde_json::from_slice(&encoded)?;
                assert_eq!(exact, persisted);
                let decoded = (
                    persisted.0.map(f64::from_bits),
                    Local {
                        origin: persisted.1.map(f64::from_bits),
                        offset: persisted.2.map(f32::from_bits),
                    },
                    Local {
                        origin: persisted.3.map(f64::from_bits),
                        offset: persisted.4.map(f32::from_bits),
                    },
                );
                let values = [
                    p.map(|x| f64::from(x as f32)),
                    decoded.0,
                    decoded.1.decode(),
                    decoded.2.decode(),
                ];
                let errors = values.map(|q| error(p, q));
                for i in 0..4 {
                    worst[i] = worst[i].max(errors[i]);
                    if errors[i] > bound {
                        failures[i] += 1;
                    }
                }
                if translation == 0. {
                    targets.push(serde_json::json!({"vertex":v.0,"side":side,"ideal":p,"local_feature":cell,"allowed_error":bound,"errors":errors,"global_f32":values[0],"anchored":residual}));
                }
            }
        }
        scenarios.push(serde_json::json!({"translation_all_axes":translation,"storage_order":["world_f32","canonical_f64","object_origin_f64_offset_f32","vertex_anchor_f64_offset_f32"],"placement_failures":failures,"max_coordinate_errors":worst,"source_operand_conditioning_failures":operand_failures}));
    }
    let full_candidate = candidate::audit(&source, &positions, &local)?;
    let representable_control = candidate::representable_control()?;
    assert_eq!(original, serde_json::to_value(&source)?);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"prototype":"private storage and complete numerical shell-candidate audits; no production publication, native checkpoint or GPU execution claim","thickness":0.0625,"placement":"centered","source_vertices":source.vertices.len(),"source_faces":source.faces.len(),"source_field_payload_unchanged":true,"all_source_positions_reconstructed_exactly":true,"storage_json_roundtrip_exact":true,"decimal_json_roundtrip_exact":true,"persistence_encoding":"existing serde decimal floats and IEEE integer bit arrays both roundtrip exactly in Rust; integer bit arrays require lossless u64 clients","normal_conditioning_failures":conditioning,"ideal_orientation_failures":orientation_failures,"scenarios":scenarios,"full_candidate":full_candidate,"representable_control":representable_control,"targets":targets})
        )?
    );
    Ok(())
}
