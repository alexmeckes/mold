//! Explicit offline fixture/catalog exports. Ignored test entry points remain
//! in the parent tests module so exact test names and runner commands stay stable.
use super::*;

pub(super) fn export_frozen_ideal_coarse_guides() {
    #[derive(Deserialize)]
    struct Fixture {
        source: PolyMesh,
        faces: Vec<FaceId>,
        params: Params,
    }
    let input = std::env::var("MESH_DIMENSIONAL_IDEAL_INPUT").expect("explicit fixture path");
    let output = std::path::PathBuf::from(
        std::env::var("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output path"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
        .join("artifacts/local");
    let parent = output.parent().unwrap().canonicalize().unwrap();
    assert!(
        parent.starts_with(root.canonicalize().unwrap()),
        "output must be under artifacts/local"
    );
    assert!(
        !output.exists(),
        "never overwrite retained or previous evidence"
    );
    let fixture: Fixture = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let guides = shape::ideal_guides(&fixture.source, &fixture.faces, &fixture.params).unwrap();
    let scale = quad_support_rows::feature_scale(&fixture.source, &fixture.faces).unwrap();
    let targets = guides
        .targets
        .into_iter()
        .map(|(vertex, ideal)| {
            serde_json::json!({
                "vertex":vertex,"ideal":ideal,"scale":scale,
                "source":fixture.source.vertices[&vertex]
            })
        })
        .collect::<Vec<_>>();
    let report = serde_json::json!({
        "kind":"dimensional_coarse_ideal_guides","targets":targets,"scale":scale
    });
    std::fs::write(output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}

pub(super) fn export_explicit_background_positive_fixture() {
    let output = std::path::PathBuf::from(
        std::env::var("MESH_DIMENSIONAL_POSITIVE_OUTPUT").expect("explicit output path"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
        .join("artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(
        output
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .starts_with(root),
        "output must be under artifacts/local"
    );
    let (source, faces, params) = explicit_background_positive_fixture();
    // A fixture is useful as a positive integration control only after the real
    // planner and reference executor accept it with every publication guard.
    let plan = build(&source, &faces, &params).unwrap();
    assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .unwrap();
    file.write_all(
        &serde_json::to_vec_pretty(
            &serde_json::json!({"source":source,"faces":faces,"params":params}),
        )
        .unwrap(),
    )
    .unwrap();
}

pub(super) fn inspect_frozen_normal_offset_mouths() {
    #[derive(Deserialize)]
    struct Fixture {
        source: PolyMesh,
        faces: Vec<FaceId>,
        params: Params,
    }
    let input = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_INPUT").expect("explicit input"),
    );
    let output = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(output.is_absolute());
    let parent = output.parent().unwrap().canonicalize().unwrap();
    assert!(parent.starts_with(root));
    let fixture: Fixture = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let report =
        shape::inspect_normal_mouths(&fixture.source, &fixture.faces, &fixture.params).unwrap();
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join(output.file_name().unwrap()))
        .unwrap();
    file.write_all(&serde_json::to_vec_pretty(&report).unwrap())
        .unwrap();
}

pub(super) fn export_normal_offset_precision_diagnostic() {
    let output = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output"),
    );
    assert!(output.is_absolute());
    let parent = output.parent().unwrap().canonicalize().unwrap();
    let local = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(parent.starts_with(local));
    let (source, faces, mut params) = explicit_background_positive_fixture();
    params.background_mapping = BackgroundMapping::NormalOffset;
    params.background_normal = BackgroundNormalPolicy::AreaWeightedGeometric;
    let mut rows = Vec::new();
    for blend in [2., 1024.] {
        for incoming in &mut params.incoming {
            incoming.blend_length = blend;
        }
        let guides = shape::ideal_guides(&source, &faces, &params).unwrap();
        let mut represented = source.clone();
        for (&v, p) in &guides.targets {
            represented.vertices.insert(v, p.map(|x| x as f32));
        }
        let position = |v: VertexId| {
            guides
                .targets
                .get(&v)
                .copied()
                .unwrap_or(source.vertices[&v].map(f64::from))
        };
        let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
        let mut feature = f64::INFINITY;
        for id in &faces {
            let f = &represented.faces[id];
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                let d = difference(position(f.vertices[i]), position(f.vertices[j]));
                feature = feature.min(dot(d, d).sqrt());
            }
            for tri in face_triangles(&represented, f).unwrap() {
                let p = tri.map(|i| position(f.vertices[i]));
                let n = cross(difference(p[1], p[0]), difference(p[2], p[0]));
                let area = dot(n, n).sqrt();
                for i in 0..3 {
                    let d = difference(p[(i + 1) % 3], p[i]);
                    feature = feature.min(area / dot(d, d).sqrt());
                }
            }
        }
        let targets = guides
            .targets
            .iter()
            .map(|(&vertex, &ideal)| {
                let errors = ideal
                    .into_iter()
                    .zip(represented.vertices[&vertex])
                    .map(|(coordinate, represented)| (coordinate - f64::from(represented)).abs())
                    .collect::<Vec<_>>();
                let bound = feature * 2e-6;
                let violates = errors.iter().any(|error| *error > bound);
                serde_json::json!({
                    "vertex":vertex,"source":source.vertices[&vertex],"ideal":ideal,
                    "nearest_f32":represented.vertices[&vertex],"coordinate_errors":errors,
                    "bound":bound,"violates_placement":violates
                })
            })
            .collect::<Vec<_>>();
        rows.push(serde_json::json!({
            "blend_length":blend,
            "source_feature":quad_support_rows::feature_scale(&source,&faces).unwrap(),
            "ideal_result_feature":feature,"result_placement_bound":feature*2e-6,
            "targets":targets,
            "build_result":match build(&source,&faces,&params) {
                Ok(_)=>"passed".to_string(),Err(error)=>error.to_string()
            }
        }));
    }
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join(output.file_name().unwrap()))
        .unwrap();
    let report = serde_json::json!({
        "scope":"synthetic model diagnostic; original panel and production precision unchanged",
        "source":source,"faces":faces,"params":params,"variants":rows
    });
    file.write_all(&serde_json::to_vec_pretty(&report).unwrap())
        .unwrap();
}
