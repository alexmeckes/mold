//! Bounded, read-only deeper LOD evidence; no modeling policy or kernel changes.
//! Run from the workspace root. Outputs must use a fresh artifacts/local directory.
use mesh_model::{
    PolyMesh, VertexId,
    game::derived::{self, LodAssessmentOptions, LodOptions},
    quality,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[path = "deep_lod_assets/fixtures.rs"]
mod fixtures;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Pair = [VertexId; 2];

fn pair(mut v: Pair) -> Pair {
    v.sort();
    v
}

fn corner_class(
    mesh: &PolyMesh,
    face: mesh_model::FaceId,
    index: usize,
    numeric_equality: bool,
) -> String {
    let f = &mesh.faces[&face];
    // Reducer pin identification uses numeric equality; preservation audits retain bits.
    let bits = |x: f32| {
        if numeric_equality && x == 0. {
            0
        } else {
            x.to_bits()
        }
    };
    serde_json::to_string(&json!({
        "uv0_bits": f.corner_uvs[index].map(bits),
        "uv1_bits": mesh.game_attributes.uv1.get(&face).map(|u| u[index].map(bits)),
        "color_bits": mesh.game_attributes.colors.get(&face).map(|u| u[index].map(bits)),
        "material": f.material,
        "shading": f.shading,
    }))
    .unwrap()
}

fn vertex_classes(mesh: &PolyMesh, numeric_equality: bool) -> BTreeMap<VertexId, BTreeSet<String>> {
    let mut classes = BTreeMap::<VertexId, BTreeSet<String>>::new();
    for (&id, f) in &mesh.faces {
        for (i, &v) in f.vertices.iter().enumerate() {
            classes
                .entry(v)
                .or_default()
                .insert(corner_class(mesh, id, i, numeric_equality));
        }
    }
    classes
}

fn edge_sides(mesh: &PolyMesh, numeric_equality: bool) -> Result<BTreeMap<Pair, BTreeSet<String>>> {
    let mut sides = BTreeMap::<Pair, BTreeSet<String>>::new();
    for (&id, f) in &mesh.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            let (a, b) = if f.vertices[a] < f.vertices[b] {
                (a, b)
            } else {
                (b, a)
            };
            sides
                .entry([f.vertices[a], f.vertices[b]])
                .or_default()
                .insert(serde_json::to_string(&[
                    corner_class(mesh, id, a, numeric_equality),
                    corner_class(mesh, id, b, numeric_equality),
                ])?);
        }
    }
    Ok(sides)
}

fn edge_incidence(mesh: &PolyMesh) -> Result<BTreeMap<Pair, usize>> {
    let mut result = BTreeMap::<Pair, usize>::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs()? {
            *result
                .entry(pair([f.vertices[a], f.vertices[b]]))
                .or_default() += 1;
        }
    }
    Ok(result)
}

fn graph_connected(graph: &BTreeMap<u32, BTreeSet<u32>>) -> bool {
    let Some(&first) = graph.keys().next() else {
        return false;
    };
    let mut visited = BTreeSet::new();
    let mut stack = vec![first];
    while let Some(v) = stack.pop() {
        if visited.insert(v) {
            stack.extend(&graph[&v]);
        }
    }
    visited.len() == graph.len()
}

fn represented_topology(mesh: &PolyMesh) -> Result<Value> {
    let t = mesh_model::triangulate(mesh)?;
    let mut edges = BTreeMap::<[u32; 2], Vec<[u32; 2]>>::new();
    let mut graph = BTreeMap::<u32, BTreeSet<u32>>::new();
    let mut links = BTreeMap::<u32, BTreeMap<u32, BTreeSet<u32>>>::new();
    for triangle in &t.mesh.triangles {
        for i in 0..3 {
            let a = triangle[i];
            let b = triangle[(i + 1) % 3];
            let c = triangle[(i + 2) % 3];
            edges.entry([a.min(b), a.max(b)]).or_default().push([a, b]);
            graph.entry(a).or_default().insert(b);
            graph.entry(b).or_default().insert(a);
            let link = links.entry(a).or_default();
            link.entry(b).or_default().insert(c);
            link.entry(c).or_default().insert(b);
        }
    }
    let closed_oriented_edges = edges
        .values()
        .all(|incident| incident.len() == 2 && incident[0] == [incident[1][1], incident[1][0]]);
    let connected = graph_connected(&graph);
    let no_isolated_vertices = graph.len() == mesh.vertices.len();
    let cyclic_vertex_links = links
        .values()
        .all(|link| graph_connected(link) && link.values().all(|neighbors| neighbors.len() == 2));
    let euler_characteristic =
        graph.len() as isize - edges.len() as isize + t.mesh.triangles.len() as isize;
    Ok(json!({
        "represented_vertices_used": graph.len(), "represented_edges_including_diagonals": edges.len(),
        "represented_triangles": t.mesh.triangles.len(), "connected": connected,
        "no_isolated_vertices": no_isolated_vertices, "closed_oppositely_oriented_edge_incidence_two": closed_oriented_edges,
        "every_vertex_link_one_cycle": cyclic_vertex_links, "euler_characteristic": euler_characteristic,
        "one_closed_connected_genus_zero_triangle_manifold": connected && no_isolated_vertices && closed_oriented_edges && cyclic_vertex_links && euler_characteristic == 2,
    }))
}

/// Independent public-data audit. Counts are not reducer internal rejection reasons.
fn protected_audit(source: &PolyMesh, candidate: &PolyMesh) -> Result<Value> {
    let source_classes = vertex_classes(source, false);
    let candidate_classes = vertex_classes(candidate, false);
    let source_pin_classes = vertex_classes(source, true);
    let source_sides = edge_sides(source, false)?;
    let candidate_sides = edge_sides(candidate, false)?;
    let source_pin_sides = edge_sides(source, true)?;
    let incidence = edge_incidence(source)?;
    let candidate_edges = candidate
        .edges
        .iter()
        .map(|(&id, e)| (pair(e.vertices), (id, e)))
        .collect::<BTreeMap<_, _>>();
    let mut protected = source_pin_classes
        .iter()
        .filter(|(_, c)| c.len() > 1)
        .map(|(&v, _)| v)
        .collect::<BTreeSet<_>>();
    let mut edge_records = Vec::new();
    for (&id, edge) in &source.edges {
        let ends = pair(edge.vertices);
        let boundary = incidence[&ends] != 2;
        let discontinuous = source_pin_sides[&ends].len() > 1;
        if !(boundary || edge.seam || edge.crease > 0. || discontinuous) {
            continue;
        }
        protected.extend(ends);
        let current = candidate_edges.get(&ends);
        let positions_exact = ends.iter().all(|v| {
            candidate.vertices.get(v).map(|p| p.map(f32::to_bits))
                == Some(source.vertices[v].map(f32::to_bits))
        });
        let edge_id_exact = current.is_some_and(|(current_id, _)| *current_id == id);
        let metadata_exact = current.is_some_and(|(_, e)| {
            e.seam == edge.seam && e.crease.to_bits() == edge.crease.to_bits()
        });
        let side_classes_exact = candidate_sides.get(&ends) == source_sides.get(&ends);
        edge_records.push(json!({
            "source_edge": id, "source_vertices": ends,
            "boundary": boundary, "seam": edge.seam, "crease": edge.crease,
            "corner_or_material_or_shading_discontinuity": discontinuous,
            "segment_present": current.is_some(), "endpoint_positions_bit_exact": positions_exact,
            "edge_id_exact": edge_id_exact,
            "seam_crease_metadata_bit_exact": metadata_exact,
            "endpoint_corner_side_classes_exact": side_classes_exact,
            "passed": positions_exact && edge_id_exact && metadata_exact && side_classes_exact,
        }));
    }
    let mut vertex_records = Vec::new();
    for &v in &protected {
        let position_exact = candidate.vertices.get(&v).map(|p| p.map(f32::to_bits))
            == Some(source.vertices[&v].map(f32::to_bits));
        let classes_exact = candidate_classes.get(&v) == source_classes.get(&v);
        vertex_records.push(json!({
            "source_vertex": v, "position_bit_exact": position_exact,
            "distinct_incident_corner_classes_exact": classes_exact,
            "source_class_count": source_classes.get(&v).map(BTreeSet::len),
            "candidate_class_count": candidate_classes.get(&v).map(BTreeSet::len),
            "passed": position_exact && classes_exact,
        }));
    }
    let channels_complete = |m: &PolyMesh| {
        m.faces.iter().all(|(id, f)| {
            f.corner_uvs.len() == f.vertices.len()
                && m.game_attributes
                    .uv1
                    .get(id)
                    .is_some_and(|u| u.len() == f.vertices.len())
                && m.game_attributes
                    .colors
                    .get(id)
                    .is_some_and(|u| u.len() == f.vertices.len())
        })
    };
    let labels = |m: &PolyMesh| {
        m.faces
            .values()
            .map(|f| serde_json::to_string(&(f.material, f.shading)).unwrap())
            .collect::<BTreeSet<_>>()
    };
    let material_shading_labels_exact = labels(source) == labels(candidate);
    let passed = edge_records
        .iter()
        .chain(&vertex_records)
        .all(|r| r["passed"] == true)
        && channels_complete(source)
        && channels_complete(candidate)
        && material_shading_labels_exact;
    let source_topology = represented_topology(source)?;
    let candidate_topology = represented_topology(candidate)?;
    let floor_applicable = passed
        && source_topology["one_closed_connected_genus_zero_triangle_manifold"] == true
        && candidate_topology["one_closed_connected_genus_zero_triangle_manifold"] == true;
    Ok(json!({
        "passed": passed,
        "scope": "Exact represented source vertex positions, protected edge segments and metadata, and distinct per-corner UV0/UV1/RGBA/material/shading classes at protected vertices and edge sides; no visual texture/deformation certification. Incident multiplicities and generated numeric edge/face IDs may change.",
        "protected_vertices": protected.len(), "protected_edges": edge_records.len(),
        "source_complete_uv0_uv1_rgba": channels_complete(source),
        "candidate_complete_uv0_uv1_rgba": channels_complete(candidate),
        "material_shading_labels_exact": material_shading_labels_exact,
        "source_topology": source_topology, "candidate_topology": candidate_topology,
        "necessary_target_floor": if floor_applicable { Some(protected.len().saturating_mul(2).saturating_sub(4)) } else { None },
        "necessary_target_floor_explanation": "Conditional F >= 2P-4 from F=2V-4 and V>=P for one closed connected genus-zero triangle manifold retaining P protected source vertices. This is a necessary bound, not proof that larger targets are reachable or a detailed rejection attribution.",
        "edges": edge_records, "vertices": vertex_records,
    }))
}

fn write_json(path: impl AsRef<Path>, value: &impl serde::Serialize) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut output = None;
    let mut selected = None;
    let mut source_only = false;
    let mut diagnostic_levels = false;
    let mut warmup = false;
    let mut repetitions = 1usize;
    let mut maximum_sampled_distance = None;
    let mut maximum_sampled_normal_deviation_degrees = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => output = Some(PathBuf::from(args.next().ok_or("missing --out value")?)),
            "--asset" => selected = Some(args.next().ok_or("missing --asset value")?),
            "--source-only" => source_only = true,
            "--diagnostic-levels" => diagnostic_levels = true,
            "--warmup" => warmup = true,
            "--maximum-sampled-distance" => {
                maximum_sampled_distance =
                    Some(args.next().ok_or("missing distance limit")?.parse()?);
            }
            "--maximum-sampled-normal-deviation-degrees" => {
                maximum_sampled_normal_deviation_degrees = Some(
                    args.next()
                        .ok_or("missing normal-deviation limit")?
                        .parse()?,
                );
            }
            "--repetitions" => {
                repetitions = args.next().ok_or("missing --repetitions value")?.parse()?
            }
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if repetitions == 0 || repetitions > 3 {
        return Err("repetitions must be 1..3".into());
    }
    let output = output.ok_or("required: --out FRESH_DIRECTORY [--asset NAME] [--source-only] [--diagnostic-levels] [--warmup] [--repetitions 1..3]")?;
    if !output.starts_with("artifacts/local")
        || output
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err("--out must be a relative directory under artifacts/local".into());
    }
    fs::create_dir(&output)?;
    let mut reports = Vec::new();
    let mut matched = false;
    for fixture in fixtures::fixtures() {
        let fixtures::Fixture {
            name,
            mesh: source,
            method,
            max_error,
            description,
        } = fixture;
        if selected.as_ref().is_some_and(|value| value != name) {
            continue;
        }
        matched = true;
        let dir = output.join(name);
        fs::create_dir(&dir)?;
        let before = source.clone();
        let source_validation_start = Instant::now();
        mesh_model::validate(&source)?;
        let source_validation_ms = source_validation_start.elapsed().as_secs_f64() * 1000.;
        let quality_options = quality::Options {
            max_samples_per_direction: 4096,
            ..Default::default()
        };
        let source_quality = quality::inspect(&source, None, &quality_options)?;
        let original_triangles = source_quality.represented_triangles;
        let targets = [75, 50, 25].map(|percent| original_triangles * percent / 100);
        let options = LodOptions {
            method,
            ..Default::default()
        };
        let assessment_options = LodAssessmentOptions {
            quality: quality_options.clone(),
            maximum_sampled_distance,
            maximum_sampled_normal_deviation_degrees,
        };
        let feasibility = derived::inspect_lod_feasibility(&source, &targets, method)?;
        let policy = json!({
            "executor": "cpu_model_public_api", "source_specification": description,
            "lod_options": options, "max_error": max_error, "targets": targets,
            "target_percent_of_original": [75, 50, 25], "target_rounding": "floor(original_triangles*percent/100)",
            "levels_independent_from_original": true,
            "protections": "unchanged built-in boundary, seam, crease, material/shading and UV/color discontinuity pins",
            "quality_options": quality_options, "shape_comparison_scope": "sampled_not_certified",
            "max_error_scope": "original cluster vertex displacement; not surface Hausdorff",
            "assessment_options": assessment_options,
        });
        write_json(dir.join("source.json"), &source)?;
        write_json(dir.join("source-quality.json"), &source_quality)?;
        write_json(dir.join("policy.json"), &policy)?;
        write_json(dir.join("feasibility.json"), &feasibility)?;
        write_json(
            dir.join("source-protected-features.json"),
            &protected_audit(&source, &source)?,
        )?;
        eprintln!(
            "{name}: validated {original_triangles} source triangles; frozen targets {targets:?}, max_error {max_error}"
        );
        if source_only {
            reports.push(json!({
                "asset": name, "policy": policy, "source_triangles": original_triangles,
                "source_validation_ms": source_validation_ms, "source_only": true,
                "source_quality": source_quality,
                "source_protected_features": protected_audit(&source, &source)?,
                "source_unchanged_serialized_bytes": serde_json::to_vec(&source)? == serde_json::to_vec(&before)?,
                "source_file": format!("{name}/source.json"),
            }));
            write_json(
                output.join("report.json"),
                &json!({"schema_version": 1, "assets": reports}),
            )?;
            continue;
        }
        if warmup {
            derived::lod_chain_with_options(&source, &targets, max_error, &options)?;
        }
        let mut timings = Vec::new();
        let mut retained = None;
        for repeat in 0..repetitions {
            let start = Instant::now();
            let chain = derived::lod_chain_with_options(&source, &targets, max_error, &options)?;
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
            timings.push(elapsed_ms);
            if let Some(previous) = &retained {
                if previous != &chain {
                    return Err("repeated chain geometry/reports differ".into());
                }
            }
            eprintln!(
                "{name}: measured chain {} completed in {elapsed_ms:.3} ms",
                repeat + 1
            );
            retained = Some(chain);
        }
        let chain = retained.unwrap();
        let mut levels = Vec::new();
        for (index, level) in chain.iter().enumerate() {
            let prefix = format!("lod-{}", [75, 50, 25][index]);
            write_json(dir.join(format!("{prefix}.json")), level)?;
            let start = Instant::now();
            let assessment =
                derived::assess_lods(&source, std::slice::from_ref(level), &assessment_options)?
                    .remove(0);
            let assessment_ms = start.elapsed().as_secs_f64() * 1000.;
            let quality_report = &assessment.quality;
            let audit = protected_audit(&source, &level.lod.mesh)?;
            write_json(dir.join(format!("{prefix}-quality.json")), &quality_report)?;
            write_json(dir.join(format!("{prefix}-assessment.json")), &assessment)?;
            write_json(
                dir.join(format!("{prefix}-protected-features.json")),
                &audit,
            )?;
            let mut standalone_ms = None;
            if diagnostic_levels {
                let start = Instant::now();
                let standalone =
                    derived::simplify_with_options(&source, targets[index], max_error, &options)?;
                standalone_ms = Some(start.elapsed().as_secs_f64() * 1000.);
                if &standalone != level {
                    return Err("standalone output differs from independent chain level".into());
                }
            }
            let mut summary = serde_json::to_value(level)?;
            summary.as_object_mut().unwrap().remove("mesh");
            summary["percent_of_original_requested"] = json!([75, 50, 25][index]);
            summary["actual_fraction_of_original"] =
                json!(level.lod.actual_triangles as f64 / original_triangles as f64);
            summary["post_chain_assessment_ms"] = json!(assessment_ms);
            summary["assessment"] = serde_json::to_value(&assessment)?;
            summary["independent_standalone_diagnostic_ms"] = json!(standalone_ms);
            summary["protected_features_passed"] = audit["passed"].clone();
            summary["necessary_target_floor"] = audit["necessary_target_floor"].clone();
            summary["requested_target_below_necessary_floor"] = json!(
                audit["necessary_target_floor"]
                    .as_u64()
                    .is_some_and(|floor| (targets[index] as u64) < floor)
            );
            summary["quality"] = serde_json::to_value(quality_report)?;
            levels.push(summary);
        }
        reports.push(json!({
            "asset": name, "policy": policy, "source_triangles": original_triangles,
            "feasibility": feasibility,
            "source_validation_ms": source_validation_ms,
            "source_unchanged_exact_partial_eq": source == before,
            "source_unchanged_serialized_bytes": serde_json::to_vec(&source)? == serde_json::to_vec(&before)?,
            "chain_timing_scope": "public lod_chain_with_options call only; includes source preparation, all independent level reductions and returned meshes; excludes fixture construction, diagnostics, serialization and full postvalidation",
            "warmup_calls": usize::from(warmup), "measured_chain_calls": repetitions,
            "chain_ms": timings, "repetitions_complete_output_exact": if repetitions > 1 { Some(true) } else { None },
            "termination_detail_limit": "First rejection per attempted placement; protected-edge skips are separate repeated generation visits. Last-pass counts describe the final pass, not proof of all possible reductions.",
            "levels": levels,
        }));
        write_json(
            output.join("report.json"),
            &json!({"schema_version": 1, "assets": reports}),
        )?;
    }
    if !matched {
        return Err("--asset did not match a fixture".into());
    }
    Ok(())
}
