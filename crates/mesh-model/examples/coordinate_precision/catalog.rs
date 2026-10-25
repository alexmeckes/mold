//! Compare an extracted complete coarse-stage ideal guide catalog.
use super::{Local, P, error};
use serde::Deserialize;
use serde_json::json;
#[derive(Deserialize)]
struct Target {
    vertex: u64,
    ideal: P,
    source: P,
    scale: f64,
}
#[derive(Deserialize)]
struct Catalog {
    kind: String,
    targets: Vec<Target>,
}
pub(super) fn run(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let catalog: Catalog = serde_json::from_slice(&std::fs::read(path)?)?;
    let first = catalog
        .targets
        .first()
        .ok_or("empty target catalog")?
        .source;
    let mut scenarios = Vec::new();
    let mut targets = Vec::new();
    for translation in [0., 1024., 1e6] {
        let mut failures = [0usize; 4];
        let mut worst = [0f64; 4];
        let mut conditioning = 0;
        for t in &catalog.targets {
            let p = t.ideal.map(|x| x + translation);
            let anchor = t.source.map(|x| x + translation);
            let origin = first.map(|x| x + translation);
            let bound = t.scale * 2e-6;
            let local = Local::encode(p, anchor);
            let object = Local::encode(p, origin);
            let encoded = serde_json::to_vec(&(p, local.clone(), object.clone()))?;
            let decoded: (P, Local, Local) = serde_json::from_slice(&encoded)?;
            assert!(decoded == (p, local.clone(), object.clone()));
            let values = [
                p.map(|x| f64::from(x as f32)),
                decoded.0,
                decoded.2.decode(),
                decoded.1.decode(),
            ];
            let errors = values.map(|q| error(p, q));
            for i in 0..4 {
                worst[i] = worst[i].max(errors[i]);
                if errors[i] > bound {
                    failures[i] += 1;
                }
            }
            if p.iter().chain(&anchor).any(|x| x.abs() > t.scale * 1e8) {
                conditioning += 1;
            }
            if translation == 0. {
                targets.push(json!({"vertex":t.vertex,"ideal":t.ideal,"source":t.source,"scale":t.scale,"bound":bound,"errors":errors}));
            }
        }
        scenarios.push(json!({"translation_all_axes":translation,"storage_order":["world_f32","canonical_f64","first_source_origin_f64_offset_f32","vertex_source_anchor_f64_offset_f32"],"placement_failures":failures,"maximum_coordinate_error":worst,"operand_conditioning_failures":conditioning}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"scope":"complete extracted coarse target arithmetic only; no downstream core/geometry/recipe publication claim","kind":catalog.kind,"target_count":catalog.targets.len(),"decimal_json_roundtrip_exact":true,"scenarios":scenarios,"targets":targets})
        )?
    );
    Ok(())
}
