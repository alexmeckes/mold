//! Explicit CPU export representation. Canonical coordinates are never modified.
use super::*;
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportV1 {
    pub reconstruction_arithmetic: String,
    pub local_origin: [f64; 3],
    pub local_scale: f64,
    pub placement: [f64; 3],
    /// Euclidean error using the actual serialized JSON transform in f64.
    pub max_world_error: f64,
    /// Diagnostic only: a consumer using f32 transform arithmetic may lose detail.
    pub max_f32_consumer_world_error: f64,
    /// Local f32 quantization error rescaled to model units.
    pub max_local_position_error: f64,
    /// Additional error from JSON transform serialization, in model units.
    pub max_transform_error: f64,
    pub vertex_count: usize,
    pub face_count: usize,
    pub triangle_count: usize,
}
pub struct ExportV1 {
    pub bytes: Vec<u8>,
    pub report: ReportV1,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseQuantizationReport {
    pub max_world_error: f64,
    pub vertices: usize,
    pub faces: usize,
}

impl PreciseMeshV1 {
    /// Convert this binary64 mesh into a validated binary32 `PolyMesh`,
    /// rejecting any non-finite coordinate, f32 overflow, per-vertex world
    /// error above `max_world_error`, or post-quantization geometry failure.
    pub fn to_poly_mesh(
        &self,
        max_world_error: f64,
    ) -> Result<(PolyMesh, PreciseQuantizationReport), ModelError> {
        if !max_world_error.is_finite() || max_world_error < 0.0 {
            return Err(invalid(
                "precise quantization requires finite non-negative max_world_error",
            ));
        }
        let mut vertices = BTreeMap::new();
        let mut measured_max_error = 0.0f64;
        for (&id, &p) in &self.vertices {
            if p.iter().any(|x| !x.is_finite()) {
                return Err(invalid(
                    "precise quantization encountered non-finite coordinate",
                ));
            }
            let q = p.map(|x| x as f32);
            if q.iter().any(|x| !x.is_finite()) {
                return Err(invalid(
                    "precise quantization overflows finite f32 coordinates",
                ));
            }
            let err = norm(std::array::from_fn(|k| f64::from(q[k]) - p[k]));
            if !err.is_finite() || err > max_world_error {
                return Err(unsupported(format!(
                    "precise quantization world error {} exceeds caller tolerance {}",
                    err, max_world_error
                )));
            }
            measured_max_error = measured_max_error.max(err);
            vertices.insert(id, q);
        }
        let poly = PolyMesh {
            game_attributes: self.game_attributes.clone(),
            vertices,
            faces: self.faces.clone(),
            edges: self.edges.clone(),
            next_id: self.next_id,
        };
        crate::validate(&poly)?;
        let report = PreciseQuantizationReport {
            max_world_error: measured_max_error,
            vertices: poly.vertices.len(),
            faces: poly.faces.len(),
        };
        Ok((poly, report))
    }
}
// Triangles retain orientation under cyclic corner rotation. Sort a complete
// multiset so duplicate/missing triangles and either diagonal remain observable.
fn oriented_triangle_indices(triangles: Vec<[usize; 3]>) -> Vec<[usize; 3]> {
    let mut canonical = triangles
        .into_iter()
        .map(|t| {
            [t, [t[1], t[2], t[0]], [t[2], t[0], t[1]]]
                .into_iter()
                .min()
                .unwrap()
        })
        .collect::<Vec<_>>();
    canonical.sort();
    canonical
}

pub fn glb(
    mesh: &PreciseMeshV1,
    options: &game::export::Options,
    max_world_error: f64,
) -> Result<ExportV1, ModelError> {
    if mesh.faces.is_empty() || mesh.faces.len() > 65536 {
        return Err(invalid(
            "precise export requires 1..65536 distinct live faces",
        ));
    }
    glb_selected(
        mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        [0.; 3],
        options,
        max_world_error,
    )
}
/// Selected faces retain their topology and corner fields. Placement is an
/// explicit output translation in model coordinates, before the Z-up to Y-up map.
pub fn glb_selected(
    mesh: &PreciseMeshV1,
    faces: &[FaceId],
    placement: [f64; 3],
    options: &game::export::Options,
    tolerance: f64,
) -> Result<ExportV1, ModelError> {
    if !tolerance.is_finite()
        || tolerance <= 0.
        || placement.iter().any(|x| !x.is_finite())
        || options.pivot != [0.; 3]
    {
        return Err(invalid(
            "precise export requires positive finite tolerance, finite placement and zero legacy pivot",
        ));
    }
    if faces.is_empty() || faces.len() > 65536 {
        return Err(invalid(
            "precise export requires 1..65536 distinct live faces",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || selected.len() > 65536
        || selected.iter().any(|f| !mesh.faces.contains_key(f))
    {
        return Err(invalid(
            "precise export requires 1..65536 distinct live faces",
        ));
    }
    validate(mesh)?;
    let mut source = mesh.clone();
    source.faces.retain(|f, _| selected.contains(f));
    let vertices = source
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    source.vertices.retain(|v, _| vertices.contains(v));
    let boundaries = source
        .faces
        .values()
        .flat_map(|f| {
            f.boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(a, b)| key([f.vertices[a], f.vertices[b]]))
        })
        .collect::<BTreeSet<_>>();
    source
        .edges
        .retain(|_, e| boundaries.contains(&key(e.vertices)));
    source
        .game_attributes
        .colors
        .retain(|f, _| selected.contains(f));
    source
        .game_attributes
        .uv1
        .retain(|f, _| selected.contains(f));
    validate(&source)?;
    let origin = *source.vertices.first_key_value().unwrap().1;
    let scale = source
        .vertices
        .values()
        .flat_map(|p| (0..3).map(move |k| (p[k] - origin[k]).abs()))
        .fold(0., f64::max);
    if !scale.is_finite() || !(scale as f32).is_finite() || scale <= 0. {
        return Err(invalid("precise export has no finite extent"));
    }
    let mut local = PolyMesh {
        vertices: source
            .vertices
            .iter()
            .map(|(&v, p)| {
                (
                    v,
                    std::array::from_fn(|k| ((p[k] - origin[k]) / scale) as f32),
                )
            })
            .collect(),
        faces: source.faces.clone(),
        edges: source.edges.clone(),
        next_id: source.next_id,
        game_attributes: source.game_attributes.clone(),
    };
    // Undeclared planar quads use a deterministic precise triangulation that
    // can differ from the legacy exporter's ear clipping. Freeze that canonical
    // choice on this output-only copy, including its geometric fold checks.
    // Authored source face metadata and coordinates remain unchanged.
    for (&id, face) in &source.faces {
        if face.vertices.len() == 4 && face.quad_diagonal.is_none() {
            local.faces.get_mut(&id).unwrap().quad_diagonal =
                Some(match face_indices(&source, face)?.as_slice() {
                    [[0, 1, 2], [0, 2, 3]] => QuadDiagonal::ZeroTwo,
                    [[0, 1, 3], [1, 2, 3]] => QuadDiagonal::OneThree,
                    _ => return Err(invalid("unexpected precise quad triangulation")),
                });
        }
    }
    crate::validate(&local)?;
    for (id, face) in &source.faces {
        if oriented_triangle_indices(face_indices(&source, face)?)
            != oriented_triangle_indices(face_triangles(&local, &local.faces[id])?)
        {
            return Err(unsupported(
                "precise export conversion changes triangulation",
            ));
        }
    }
    let raw = game::export::glb(&local, options)?;
    let jl = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
    let mut root: Value =
        serde_json::from_slice(&raw[20..20 + jl]).map_err(|e| invalid(e.to_string()))?;
    let bin = &raw[28 + jl..];
    let translation: [f64; 3] = std::array::from_fn(|k| origin[k] + placement[k]);
    if translation
        .iter()
        .any(|x| !x.is_finite() || !(*x as f32).is_finite())
    {
        return Err(invalid("precise export placement overflows"));
    }
    root["nodes"] = json!([
        {"name":"model_z_up_to_gltf_y_up","matrix":[1.,0.,0.,0.,0.,0.,-1.,0.,0.,1.,0.,0.,0.,0.,0.,1.],"children":[1]},
        {"name":"precise_local_asset","mesh":0,"translation":translation,"scale":[scale,scale,scale]}
    ]);
    root["asset"]["generator"] = json!("geometry explicit precise local f32 export");
    let encoded = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    // Audit the serialized JSON transform and actual binary POSITION streams,
    // in their material-grouped, split-corner order.
    let decoded: Value = serde_json::from_slice(&encoded).map_err(|e| invalid(e.to_string()))?;
    let t: [f64; 3] =
        std::array::from_fn(|k| decoded["nodes"][1]["translation"][k].as_f64().unwrap());
    let s = decoded["nodes"][1]["scale"][0].as_f64().unwrap();
    let mut report = ReportV1 {
        reconstruction_arithmetic: "binary64 decoded JSON transform and binary32 stored positions"
            .into(),
        local_origin: origin,
        local_scale: scale,
        placement,
        max_world_error: 0.,
        max_f32_consumer_world_error: 0.,
        max_local_position_error: 0.,
        max_transform_error: 0.,
        vertex_count: source.vertices.len(),
        face_count: source.faces.len(),
        triangle_count: 0,
    };
    let mut reconstructed = source.clone();
    for primitive in decoded["meshes"][0]["primitives"].as_array().unwrap() {
        let material_index = primitive["material"].as_u64().unwrap() as usize;
        let name = decoded["materials"][material_index]["name"]
            .as_str()
            .unwrap();
        let material: u32 = name.strip_prefix("material_").unwrap().parse().unwrap();
        let accessor =
            &decoded["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let view = &decoded["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let base = view["byteOffset"].as_u64().unwrap() as usize;
        let mut corner = 0;
        for (&id, face) in source.faces.iter().filter(|(_, f)| f.material == material) {
            // Follow the actual owned exporter corner order. It may cyclically
            // rotate a triangle without changing its represented orientation.
            for tri in face_triangles(&local, &local.faces[&id])? {
                report.triangle_count += 1;
                for i in tri {
                    let v = face.vertices[i];
                    let p = source.vertices[&v];
                    let q: [f64; 3] = std::array::from_fn(|k| {
                        f64::from(f32::from_le_bytes(
                            bin[base + corner * 12 + k * 4..base + corner * 12 + k * 4 + 4]
                                .try_into()
                                .unwrap(),
                        ))
                    });
                    let actual = std::array::from_fn(|k| t[k] + q[k] * s);
                    let consumer: [f64; 3] = std::array::from_fn(|k| {
                        f64::from((t[k] as f32) + (q[k] as f32) * (s as f32))
                    });
                    let ideal = std::array::from_fn(|k| p[k] + placement[k]);
                    report.max_f32_consumer_world_error = report
                        .max_f32_consumer_world_error
                        .max(norm(sub(consumer, ideal)));
                    report.max_world_error = report.max_world_error.max(norm(sub(actual, ideal)));
                    report.max_local_position_error =
                        report
                            .max_local_position_error
                            .max(norm(std::array::from_fn(|k| {
                                q[k] * scale - (p[k] - origin[k])
                            })));
                    report.max_transform_error =
                        report
                            .max_transform_error
                            .max(norm(std::array::from_fn(|k| {
                                (t[k] + q[k] * s) - (translation[k] + q[k] * scale)
                            })));
                    reconstructed
                        .vertices
                        .insert(v, std::array::from_fn(|k| actual[k] - placement[k]));
                    corner += 1;
                }
            }
        }
        if corner != accessor["count"].as_u64().unwrap() as usize {
            return Err(invalid("precise export position stream count mismatch"));
        }
    }
    if !report.max_f32_consumer_world_error.is_finite() {
        return Err(unsupported(
            "precise export f32 consumer transform overflows",
        ));
    }
    if !report.max_world_error.is_finite() || report.max_world_error > tolerance {
        return Err(unsupported(format!(
            "precise export reconstructed world error {} exceeds caller tolerance {}",
            report.max_world_error, tolerance
        )));
    }
    validate(&reconstructed)?;
    for ((_, ids, p), (_, other, q)) in triangles(&source)?
        .into_iter()
        .zip(triangles(&reconstructed)?)
    {
        if ids != other
            || dot(
                cross(sub(p[1], p[0]), sub(p[2], p[0])),
                cross(sub(q[1], q[0]), sub(q[2], q[0])),
            ) <= 0.
        {
            return Err(unsupported("precise export reverses source triangle"));
        }
    }
    let mut encoded = encoded;
    while encoded.len() % 4 != 0 {
        encoded.push(b' ');
    }
    let size = u32::try_from(28 + encoded.len() + bin.len())
        .map_err(|_| unsupported("precise GLB exceeds u32 length"))?;
    let mut bytes = Vec::new();
    bytes.extend(b"glTF");
    bytes.extend(2u32.to_le_bytes());
    bytes.extend(size.to_le_bytes());
    bytes.extend((encoded.len() as u32).to_le_bytes());
    bytes.extend(0x4e4f534au32.to_le_bytes());
    bytes.extend(encoded);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(0x004e4942u32.to_le_bytes());
    bytes.extend(bin);
    Ok(ExportV1 { bytes, report })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PreciseMeshV1 {
        let mut m = PreciseMeshV1::default();
        let o = 1024.123456789;
        m.vertices = BTreeMap::from([
            (VertexId(1), [o, 0., 0.]),
            (VertexId(2), [o + 1e-7, 1.11111111e-8, 0.]),
            (VertexId(3), [o, 1.234567891e-7, 0.]),
        ]);
        m.faces.insert(
            FaceId(4),
            PolyFace {
                vertices: vec![VertexId(1), VertexId(2), VertexId(3)],
                corner_uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
                material: 7,
                shading: Default::default(),
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        for (i, pair) in [[1, 2], [2, 3], [3, 1]].into_iter().enumerate() {
            m.edges.insert(
                EdgeId(i as u64 + 5),
                PolyEdge {
                    vertices: pair.map(VertexId),
                    crease: 0.,
                    seam: false,
                },
            );
        }
        m.next_id = 8;
        m.game_attributes
            .uv1
            .insert(FaceId(4), vec![[0.25, 0.5]; 3]);
        m.game_attributes
            .colors
            .insert(FaceId(4), vec![[0.1, 0.2, 0.3, 1.]; 3]);
        m
    }
    // Independently read binary accessor values, never using the export audit.
    fn read(bytes: &[u8], root: &Value, accessor: usize, width: usize) -> Vec<Vec<f64>> {
        let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let a = &root["accessors"][accessor];
        let view = &root["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let base = 28
            + jl
            + view["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        (0..a["count"].as_u64().unwrap() as usize)
            .map(|i| {
                (0..width)
                    .map(|k| {
                        f64::from(f32::from_le_bytes(
                            bytes[base + (i * width + k) * 4..base + (i * width + k + 1) * 4]
                                .try_into()
                                .unwrap(),
                        ))
                    })
                    .collect()
            })
            .collect()
    }
    #[test]
    fn stored_glb_positions_transform_and_corner_fields_are_independently_decoded() {
        let m = fixture();
        let before = m.clone();
        let out =
            glb_selected(&m, &[FaceId(4)], [-16., 0., 3.], &Default::default(), 1e-12).unwrap();
        assert_eq!(m, before);
        let jl = u32::from_le_bytes(out.bytes[12..16].try_into().unwrap()) as usize;
        let root: Value = serde_json::from_slice(&out.bytes[20..20 + jl]).unwrap();
        let prim = &root["meshes"][0]["primitives"][0];
        assert_eq!(root["materials"][0]["name"], "material_7");
        let attrs = &prim["attributes"];
        let positions = read(
            &out.bytes,
            &root,
            attrs["POSITION"].as_u64().unwrap() as usize,
            3,
        );
        let uv = read(
            &out.bytes,
            &root,
            attrs["TEXCOORD_0"].as_u64().unwrap() as usize,
            2,
        );
        assert_eq!(uv, vec![vec![0., 0.], vec![1., 0.], vec![0., 1.]]);
        assert_eq!(
            read(
                &out.bytes,
                &root,
                attrs["TEXCOORD_1"].as_u64().unwrap() as usize,
                2
            ),
            vec![vec![0.25, 0.5]; 3]
        );
        assert_eq!(
            read(
                &out.bytes,
                &root,
                attrs["NORMAL"].as_u64().unwrap() as usize,
                3
            ),
            vec![vec![0., 0., 1.]; 3]
        );
        assert!(attrs.get("COLOR_0").is_some());
        assert!(attrs.get("TANGENT").is_some());
        let node = &root["nodes"][1];
        for (i, p) in positions.iter().enumerate() {
            let actual: Vec<f64> = (0..3)
                .map(|k| {
                    node["translation"][k].as_f64().unwrap()
                        + p[k] * node["scale"][k].as_f64().unwrap()
                })
                .collect();
            let expected = m.vertices[&VertexId(i as u64 + 1)];
            for k in 0..3 {
                assert!((actual[k] - (expected[k] + [-16., 0., 3.][k])).abs() < 1e-12);
            }
            // Actual root matrix maps (x,y,z) to (x,z,-y).
            let mat = root["nodes"][0]["matrix"].as_array().unwrap();
            let world: Vec<f64> = (0..3)
                .map(|row| {
                    (0..3)
                        .map(|k| mat[k * 4 + row].as_f64().unwrap() * actual[k])
                        .sum::<f64>()
                        + mat[12 + row].as_f64().unwrap()
                })
                .collect();
            assert_eq!(world, vec![actual[0], actual[2], -actual[1]]);
        }
        assert!(out.report.max_f32_consumer_world_error > 1e-7);
    }
    #[test]
    fn placed_legacy_box_exports_canonical_oriented_triangles_without_source_edits() {
        let ordinary = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [1., 2., 3.] }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut mesh = PreciseMeshV1::from(&ordinary);
        assert!(mesh.faces.values().all(|f| f.quad_diagonal.is_none()));
        for p in mesh.vertices.values_mut() {
            p[0] += 16.123456789;
        }
        let before = mesh.clone();
        let out = glb_selected(
            &mesh,
            &mesh.faces.keys().copied().collect::<Vec<_>>(),
            [-16., 0., 0.],
            &Default::default(),
            1e-6,
        )
        .unwrap();
        assert_eq!(mesh, before);
        let jl = u32::from_le_bytes(out.bytes[12..16].try_into().unwrap()) as usize;
        let root: Value = serde_json::from_slice(&out.bytes[20..20 + jl]).unwrap();
        let primitive = &root["meshes"][0]["primitives"][0];
        let positions = read(
            &out.bytes,
            &root,
            primitive["attributes"]["POSITION"].as_u64().unwrap() as usize,
            3,
        );
        let normals = read(
            &out.bytes,
            &root,
            primitive["attributes"]["NORMAL"].as_u64().unwrap() as usize,
            3,
        );
        let t = &root["nodes"][1]["translation"];
        let scale = root["nodes"][1]["scale"][0].as_f64().unwrap();
        let decoded = positions
            .iter()
            .map(|q| std::array::from_fn::<_, 3, _>(|k| t[k].as_f64().unwrap() + q[k] * scale))
            .collect::<Vec<_>>();
        let mut index = 0;
        for face in mesh.faces.values() {
            // This positive convex planar box has the precise zero-two default.
            for tri in [[0, 1, 2], [0, 2, 3]] {
                let points = tri.map(|i| mesh.vertices[&face.vertices[i]]);
                for (corner, expected) in points.iter().enumerate() {
                    for k in 0..3 {
                        assert!(
                            (decoded[index + corner][k] - (expected[k] + [-16., 0., 0.][k])).abs()
                                < 1e-6
                        );
                    }
                }
                let actual_normal = cross(
                    sub(decoded[index + 1], decoded[index]),
                    sub(decoded[index + 2], decoded[index]),
                );
                let source_normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
                assert!(dot(actual_normal, source_normal) > 0.);
                assert!(dot(actual_normal, std::array::from_fn(|k| normals[index][k])) > 0.);
                index += 3;
            }
        }
        assert_eq!(index, decoded.len());
        assert_eq!(out.report.triangle_count, 12);
    }
    #[test]
    fn original_unrelated_capped_sweep_exports_actual_cyclic_triangle_order() {
        // Exact unrelated component extracted from reference-baseline's final
        // precise_get_mesh/precise_resolve in precise-canopy-final-1. The source
        // fixture is never rounded or triangulated to accommodate export.
        let mesh: PreciseMeshV1 = serde_json::from_str(include_str!(
            "../../tests/fixtures/precise-export-unrelated.json"
        ))
        .unwrap();
        assert_eq!(mesh.faces.len(), 10);
        let before = mesh.clone();
        let placement = [-44., 0., 0.15];
        let output = glb_selected(
            &mesh,
            &mesh.faces.keys().copied().collect::<Vec<_>>(),
            placement,
            &Default::default(),
            4e-7,
        )
        .unwrap();
        assert_eq!(mesh, before);
        let jl = u32::from_le_bytes(output.bytes[12..16].try_into().unwrap()) as usize;
        let root: Value = serde_json::from_slice(&output.bytes[20..20 + jl]).unwrap();
        let primitive = &root["meshes"][0]["primitives"][0];
        let points = read(
            &output.bytes,
            &root,
            primitive["attributes"]["POSITION"].as_u64().unwrap() as usize,
            3,
        );
        let t = &root["nodes"][1]["translation"];
        let scale = root["nodes"][1]["scale"][0].as_f64().unwrap();
        let mut actual = Vec::new();
        for tri in points.as_chunks::<3>().0 {
            let ids = tri
                .iter()
                .map(|q| {
                    let world: [f64; 3] =
                        std::array::from_fn(|k| t[k].as_f64().unwrap() + q[k] * scale);
                    let matches = mesh
                        .vertices
                        .iter()
                        .filter_map(|(&v, p)| {
                            (norm(std::array::from_fn(|k| world[k] - (p[k] + placement[k])))
                                <= 4e-7)
                                .then_some(v.0 as usize)
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(matches.len(), 1);
                    matches[0]
                })
                .collect::<Vec<_>>();
            actual.push([ids[0], ids[1], ids[2]]);
        }
        let expected = mesh
            .faces
            .values()
            .flat_map(|f| {
                if f.vertices.len() == 3 {
                    vec![[
                        f.vertices[0].0 as usize,
                        f.vertices[1].0 as usize,
                        f.vertices[2].0 as usize,
                    ]]
                } else {
                    assert_eq!(f.vertices.len(), 4);
                    vec![
                        [
                            f.vertices[0].0 as usize,
                            f.vertices[1].0 as usize,
                            f.vertices[2].0 as usize,
                        ],
                        [
                            f.vertices[0].0 as usize,
                            f.vertices[2].0 as usize,
                            f.vertices[3].0 as usize,
                        ],
                    ]
                }
            })
            .collect();
        assert_eq!(
            oriented_triangle_indices(actual),
            oriented_triangle_indices(expected)
        );
        assert_eq!(output.report.triangle_count, 12);
    }
    #[test]
    fn triangulation_comparison_accepts_only_oriented_multiset_equivalence() {
        let expected = oriented_triangle_indices(vec![[0, 1, 2], [0, 2, 3]]);
        assert_eq!(
            expected,
            oriented_triangle_indices(vec![[2, 3, 0], [1, 2, 0]])
        );
        for changed in [
            vec![[0, 2, 1], [0, 2, 3]],
            vec![[0, 1, 3], [1, 2, 3]],
            vec![[0, 1, 2]],
            vec![[0, 1, 2], [0, 2, 3], [0, 1, 2]],
        ] {
            assert_ne!(expected, oriented_triangle_indices(changed));
        }
    }
    #[test]
    fn strict_tolerance_and_invalid_targets_reject_without_mutation() {
        let m = fixture();
        let before = m.clone();
        assert!(glb(&m, &Default::default(), 1e-30).is_err());
        assert!(
            glb_selected(
                &m,
                &[FaceId(4), FaceId(4)],
                [0.; 3],
                &Default::default(),
                1.
            )
            .is_err()
        );
        assert!(glb_selected(&m, &[FaceId(999)], [0.; 3], &Default::default(), 1.).is_err());
        assert_eq!(m, before);
    }
    #[test]
    fn local_conversion_that_collapses_thin_geometry_rejects() {
        let mut m = fixture();
        // A single-chart export cannot retain an arbitrarily broad dynamic range.
        m.vertices
            .insert(VertexId(2), [1024.123456789 + 1e-12, 0., 0.]);
        m.vertices
            .insert(VertexId(3), [1024.123456789 + 1., 1e-50, 0.]);
        validate(&m).unwrap();
        assert!(glb(&m, &Default::default(), 1e-6).is_err());
    }
    #[test]
    fn to_poly_mesh_accepts_within_tolerance_and_rejects_errors() {
        let ordinary = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [1., 2., 3.] }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut precise = PreciseMeshV1::from(&ordinary);
        let first_face = *precise.faces.keys().next().unwrap();
        precise
            .game_attributes
            .uv1
            .insert(first_face, vec![[0.25, 0.75]; 4]);
        precise
            .game_attributes
            .colors
            .insert(first_face, vec![[0.2, 0.4, 0.6, 1.0]; 4]);

        // Exact binary32 coordinates round-trip with zero world error.
        let (exact_poly, exact_report) = precise.to_poly_mesh(0.0).unwrap();
        assert_eq!(exact_report.max_world_error, 0.0);
        assert_eq!(exact_report.vertices, precise.vertices.len());
        assert_eq!(exact_report.faces, precise.faces.len());
        assert_eq!(exact_poly.faces, precise.faces);
        assert_eq!(exact_poly.edges, precise.edges);
        assert_eq!(exact_poly.game_attributes, precise.game_attributes);
        assert_eq!(exact_poly.next_id, precise.next_id);

        // Slight f64 perturbation succeeds when tolerance covers f32 rounding,
        // and rejects when tolerance is tighter than actual quantization error.
        let v1 = *precise.vertices.keys().next().unwrap();
        precise.vertices.get_mut(&v1).unwrap()[0] += 1e-8;
        let (quantized, report) = precise.to_poly_mesh(1e-6).unwrap();
        assert!(report.max_world_error > 0.0 && report.max_world_error <= 1e-6);
        assert_eq!(quantized.vertices.len(), precise.vertices.len());
        assert_eq!(quantized.game_attributes, precise.game_attributes);
        assert!(precise.to_poly_mesh(1e-12).is_err());

        // Reject negative/non-finite tolerance, non-finite coords, f32 overflow,
        // and geometry that degenerates upon quantization.
        assert!(precise.to_poly_mesh(-1e-6).is_err());
        assert!(precise.to_poly_mesh(f64::NAN).is_err());
        assert!(precise.to_poly_mesh(f64::INFINITY).is_err());

        let mut nan_mesh = precise.clone();
        nan_mesh.vertices.get_mut(&v1).unwrap()[0] = f64::NAN;
        assert!(nan_mesh.to_poly_mesh(1.0).is_err());

        let mut inf_mesh = precise.clone();
        inf_mesh.vertices.get_mut(&v1).unwrap()[0] = f64::INFINITY;
        assert!(inf_mesh.to_poly_mesh(1.0).is_err());

        let mut overflow_mesh = precise.clone();
        overflow_mesh.vertices.get_mut(&v1).unwrap()[0] = 1e300;
        assert!(overflow_mesh.to_poly_mesh(1e300).is_err());

        // Fixture triangle collapses when quantized directly to global f32.
        let thin = fixture();
        assert!(thin.to_poly_mesh(1.0).is_err());
    }
}
