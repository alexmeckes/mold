use crate::Result;
use mesh_document::Document;
use mesh_model::{FaceId, PolyMesh};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn normal(m: &PolyMesh, id: FaceId) -> Result<[f64; 3]> {
    let f = &m.faces[&id];
    let ring = &f.vertices[f.ring_ranges()?[0].clone()];
    let origin = m.vertices[&ring[0]].map(f64::from);
    let mut n = [0.; 3];
    for pair in ring[1..].windows(2) {
        let c = cross(
            sub(m.vertices[&pair[0]].map(f64::from), origin),
            sub(m.vertices[&pair[1]].map(f64::from), origin),
        );
        for i in 0..3 {
            n[i] += c[i];
        }
    }
    let length = dot(n, n).sqrt();
    Ok(n.map(|v| v / length))
}
pub fn normal_faces(m: &PolyMesh, n: [f64; 3], min_dot: f64) -> Result<Vec<FaceId>> {
    Ok(mesh_model::select_normal(m, n, min_dot)?)
}
struct MeshSummary {
    triangles: usize,
    surface_area: f64,
    signed_volume: Option<f64>,
    boundary_edges: usize,
    boundary_loops: Vec<Vec<mesh_model::VertexId>>,
    components: usize,
    bounds: Value,
    neighbors: BTreeMap<FaceId, BTreeSet<FaceId>>,
}
fn mesh_summary(m: &PolyMesh) -> Result<MeshSummary> {
    let t = mesh_model::triangulate(m)?;
    let mut area = 0.;
    let mut volume = 0.;
    let origin = t
        .mesh
        .positions
        .first()
        .copied()
        .unwrap_or([0.; 3])
        .map(f64::from);
    for tri in &t.mesh.triangles {
        let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        area += dot(n, n).sqrt() * 0.5;
        volume += dot(sub(a, origin), cross(sub(b, origin), sub(c, origin))) / 6.;
    }
    let mut incidence: BTreeMap<_, Vec<FaceId>> = BTreeMap::new();
    for (&id, f) in &m.faces {
        for ring in f.rings()? {
            for i in 0..ring.len() {
                let mut edge = [ring[i], ring[(i + 1) % ring.len()]];
                edge.sort();
                incidence.entry(edge).or_default().push(id);
            }
        }
    }
    let boundary_edges = incidence.values().filter(|f| f.len() == 1).count();
    let mut boundary_next = BTreeMap::new();
    for f in m.faces.values() {
        for ring in f.rings()? {
            for i in 0..ring.len() {
                let a = ring[i];
                let b = ring[(i + 1) % ring.len()];
                let mut key = [a, b];
                key.sort();
                if incidence[&key].len() == 1 {
                    boundary_next.insert(a, b);
                }
            }
        }
    }
    let mut boundary_loops = Vec::new();
    while let Some((&start, _)) = boundary_next.first_key_value() {
        let mut ring = vec![];
        let mut cursor = start;
        loop {
            ring.push(cursor);
            cursor = boundary_next
                .remove(&cursor)
                .ok_or("broken boundary loop")?;
            if cursor == start {
                break;
            }
        }
        boundary_loops.push(ring);
    }
    let mut neighbors: BTreeMap<_, BTreeSet<_>> =
        m.faces.keys().map(|&f| (f, BTreeSet::new())).collect();
    for faces in incidence.values() {
        if faces.len() == 2 {
            neighbors.get_mut(&faces[0]).unwrap().insert(faces[1]);
            neighbors.get_mut(&faces[1]).unwrap().insert(faces[0]);
        }
    }
    let mut unseen = m.faces.keys().copied().collect::<BTreeSet<_>>();
    let mut components = 0;
    while let Some(seed) = unseen.pop_first() {
        components += 1;
        let mut stack = vec![seed];
        while let Some(f) = stack.pop() {
            for n in &neighbors[&f] {
                if unseen.remove(n) {
                    stack.push(*n);
                }
            }
        }
    }
    let bounds = if m.vertices.is_empty() {
        Value::Null
    } else {
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for p in m.vertices.values() {
            for i in 0..3 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        json!({"min":low,"max":high})
    };
    Ok(MeshSummary {
        triangles: t.mesh.triangles.len(),
        surface_area: area,
        signed_volume: if boundary_edges == 0 {
            Some(volume)
        } else {
            None
        },
        boundary_edges,
        boundary_loops,
        components,
        bounds,
        neighbors,
    })
}
fn summary_report(m: &PolyMesh, summary: &MeshSummary) -> Value {
    json!({"vertices":m.vertices.len(),"edges":m.edges.len(),"faces":m.faces.len(),"triangles":summary.triangles,"boundary_edges":summary.boundary_edges,"boundary_loops":summary.boundary_loops,"components":summary.components,"euler_characteristic":m.vertices.len() as i64-m.edges.len() as i64+m.faces.values().map(|f|1-f.hole_starts.len() as i64).sum::<i64>(),"bounds":summary.bounds,"surface_area":summary.surface_area,"signed_volume":summary.signed_volume})
}
pub fn mesh(m: &PolyMesh) -> Result<Value> {
    let summary = mesh_summary(m)?;
    let faces = m.faces.iter().map(|(&id,f)| -> Result<Value> { Ok(json!({"id":id,"vertices":f.vertices,"hole_starts":f.hole_starts,"hole_names":f.hole_names,"quad_diagonal":f.quad_diagonal,"shading":f.shading,"normal":normal(m,id)?,"material":f.material,"corner_uvs":f.corner_uvs,"neighbors":summary.neighbors[&id]})) }).collect::<Result<Vec<_>>>()?;
    let mut report = summary_report(m, &summary);
    report["edge_details"] = json!(m.edges);
    report["vertex_details"] = json!(m.vertices);
    report["game_attributes"] = json!(m.game_attributes);
    report["face_details"] = Value::Array(faces);
    Ok(report)
}
/// Internal ordinary measurement input: the shared physical summary and the
/// genuine vertex table required by the public measurement snapshot guard.
/// Construction programs, named selections and detailed surface fields are not
/// serialized for this read. Full `mesh`/`document` inspection stays unchanged.
pub fn measurement_snapshot(d: &Document) -> Result<Value> {
    let summary = mesh_summary(d.mesh())?;
    let mut mesh = summary_report(d.mesh(), &summary);
    mesh["vertex_details"] = json!(d.mesh().vertices);
    Ok(json!({"document_id":d.id(),"revision":d.revision(),"mesh":mesh}))
}

pub fn document(d: &Document) -> Result<Value> {
    let mesh = mesh(d.mesh())?;
    let mut report = json!({"document_id":d.id(),"revision":d.revision(),"components":d.content().components,"selections":d.content().selections,"outputs":d.content().outputs,"program":d.content().program.as_ref().map(|p| &p.definition),"can_undo":d.can_undo(),"can_redo":d.can_redo(),"history_base_revision":d.history_base_revision(),"retired_request_count":d.retired_request_count()});
    report["mesh"] = mesh;
    Ok(report)
}
pub fn write_obj(m: &PolyMesh, path: &Path) -> Result<()> {
    write_obj_with_options(m, path, false, crate::protocol::ObjUnits::Model, 1.0)
}
pub fn write_obj_with_options(
    m: &PolyMesh,
    path: &Path,
    triangulated: bool,
    units: crate::protocol::ObjUnits,
    metres_per_model_unit: f64,
) -> Result<()> {
    use crate::protocol::ObjUnits;
    if !metres_per_model_unit.is_finite() || metres_per_model_unit <= 0.0 {
        return Err("metres_per_model_unit must be positive and finite".into());
    }
    if matches!(units, ObjUnits::Model) && metres_per_model_unit != 1.0 {
        return Err("metres_per_model_unit conversion requires units: metres".into());
    }
    if !m.game_attributes.is_empty() {
        return Err("OBJ cannot preserve UV1/colors; use export_glb or native save".into());
    }
    if !triangulated && matches!(units, ObjUnits::Model) {
        let text = mesh_model::obj::mesh_to_obj_string(m, &BTreeMap::new())?;
        std::fs::write(path, text)?;
        return Ok(());
    }
    mesh_model::validate(m)?;
    let (triangulation, normals) = mesh_model::shading::triangulate_with_corner_normals(m)?;
    let mut slots = BTreeMap::new();
    for (i, &id) in triangulation.vertex_ids.iter().enumerate() {
        slots.insert(id, i + 1);
    }
    let total_corners: usize = m.faces.values().map(|f| f.vertices.len()).sum();
    let estimated_bytes = 256
        + m.vertices.len() * 32
        + total_corners * 24
        + normals.len() * 96
        + m.faces.len() * 48
        + normals.len() * 36;
    let mut text = String::with_capacity(estimated_bytes);
    text.push_str(if triangulated {
        "# Owned mesh kernel; triangulated OBJ; corner UVs and material groups preserved\n"
    } else {
        "# Owned mesh kernel; polygon OBJ; corner UVs and material groups preserved\n"
    });
    if matches!(units, ObjUnits::Metres) {
        writeln!(
            text,
            "# units metres; metres_per_model_unit {metres_per_model_unit}"
        )?;
    }
    if triangulated {
        writeln!(text, "# triangulated with kernel face_triangles")?;
    }
    for p in m.vertices.values() {
        if matches!(units, ObjUnits::Model) {
            writeln!(text, "v {} {} {}", p[0], p[1], p[2])?;
        } else {
            let converted = p.map(|v| f64::from(v) * metres_per_model_unit);
            if converted.iter().zip(p).any(|(&out, &source)| {
                !out.is_finite() || (source != 0.0 && (out == 0.0 || out.is_subnormal()))
            }) {
                return Err("OBJ metre conversion overflows or underflows coordinates".into());
            }
            writeln!(text, "v {} {} {}", converted[0], converted[1], converted[2])?;
        }
    }
    for f in m.faces.values() {
        for uv in &f.corner_uvs {
            writeln!(text, "vt {} {}", uv[0], uv[1])?;
        }
    }
    for triangle in &normals {
        for n in triangle {
            writeln!(text, "vn {} {} {}", n[0], n[1], n[2])?;
        }
    }
    let mut corner = 1usize;
    let mut triangle_offset = 0usize;
    let mut normal_slots: Vec<usize> = Vec::new();
    let mut corner_lookup: BTreeMap<mesh_model::VertexId, usize> = BTreeMap::new();
    for (id, f) in &m.faces {
        writeln!(text, "# logical_face {}", id.0)?;
        writeln!(text, "usemtl material_{}", f.material)?;
        let mut triangle_end = triangle_offset;
        while triangle_end < triangulation.triangle_faces.len()
            && triangulation.triangle_faces[triangle_end] == *id
        {
            triangle_end += 1;
        }
        let face_tris = &triangulation.mesh.triangles[triangle_offset..triangle_end];
        let use_map = f.vertices.len() > 8;
        if use_map {
            corner_lookup.clear();
            for (k, &vid) in f.vertices.iter().enumerate() {
                corner_lookup.insert(vid, k);
            }
        }
        let corner_index = |v_slot: u32, map: &BTreeMap<mesh_model::VertexId, usize>| -> usize {
            let vid = triangulation.vertex_ids[v_slot as usize];
            if use_map {
                map[&vid]
            } else {
                f.vertices
                    .iter()
                    .position(|&v| v == vid)
                    .expect("triangulated vertex belongs to face")
            }
        };
        if !triangulated && f.hole_starts.is_empty() && f.quad_diagonal.is_none() {
            normal_slots.clear();
            normal_slots.resize(f.vertices.len(), 0);
            for (i, triangle) in face_tris.iter().enumerate() {
                for (j, &v_slot) in triangle.iter().enumerate() {
                    let k = corner_index(v_slot, &corner_lookup);
                    if normal_slots[k] == 0 {
                        normal_slots[k] = (triangle_offset + i) * 3 + j + 1;
                    }
                }
            }
            write!(text, "f")?;
            for (k, v) in f.vertices.iter().enumerate() {
                write!(text, " {}/{}/{}", slots[v], corner + k, normal_slots[k])?;
            }
            writeln!(text)?;
        } else {
            if triangulated {
                writeln!(text, "# kernel triangles; {} holes", f.hole_starts.len())?;
            } else {
                writeln!(
                    text,
                    "# logical face triangulated to preserve holes/declared diagonal; {} holes",
                    f.hole_starts.len()
                )?;
            }
            for (i, triangle) in face_tris.iter().enumerate() {
                write!(text, "f")?;
                for (j, &v_slot) in triangle.iter().enumerate() {
                    let k = corner_index(v_slot, &corner_lookup);
                    write!(
                        text,
                        " {}/{}/{}",
                        v_slot as usize + 1,
                        corner + k,
                        (triangle_offset + i) * 3 + j + 1
                    )?;
                }
                writeln!(text)?;
            }
        }
        corner += f.vertices.len();
        triangle_offset = triangle_end;
    }
    std::fs::write(path, text)?;
    Ok(())
}
pub fn write_view(d: &Document, backend: &str, path: &Path) -> Result<()> {
    write_mesh_view(
        d.mesh(),
        d.id(),
        d.revision(),
        backend,
        path,
        None,
        ViewOptions {
            materials: &BTreeMap::new(),
            compact_normals: false,
        },
    )
}
pub struct ViewOptions<'a> {
    pub materials: &'a BTreeMap<u32, crate::protocol::ViewMaterial>,
    pub compact_normals: bool,
}

fn json_length(value: &Value) -> Result<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value)?;
    Ok(counter.0)
}

// Compare the actual JSON sizes: short numeric values and large dictionaries can
// otherwise cost more than the raw representation. Bitwise keys retain -0.0.
fn view_normals(normals: Vec<[[f32; 3]; 3]>, compact: bool) -> Result<Value> {
    if !compact || normals.is_empty() {
        return Ok(serde_json::to_value(&normals)?);
    }
    let mut slots = BTreeMap::new();
    let mut values = Vec::new();
    let mut value_lengths = Vec::new();
    let mut raw_length = 1 + normals.len() * 5;
    let indices = normals
        .iter()
        .map(|triangle| {
            triangle.map(|normal| {
                let key = normal.map(f32::to_bits);
                let index = *slots.entry(key).or_insert_with(|| {
                    let index = values.len();
                    values.push(normal);
                    // Match json!(normals), including its f32-to-JSON number conversion.
                    value_lengths.push(json_length(&json!(normal)).expect("finite normal JSON"));
                    index
                });
                raw_length += value_lengths[index];
                index
            })
        })
        .collect::<Vec<_>>();
    let dictionary = json!({"values":values,"indices":indices});
    if json_length(&dictionary)? < raw_length {
        Ok(dictionary)
    } else {
        Ok(serde_json::to_value(&normals)?)
    }
}

pub fn write_mesh_view(
    m: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
    path: &Path,
    overlay: Option<Value>,
    options: ViewOptions<'_>,
) -> Result<()> {
    let materials = options.materials;
    let (t, normals) = mesh_model::shading::triangulate_with_corner_normals(m)?;
    let slots = t
        .vertex_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<BTreeMap<_, _>>();
    let edges = m
        .edges
        .values()
        .map(|edge| edge.vertices.map(|id| slots[&id]))
        .collect::<Vec<_>>();
    let mut snapshot = json!({"document":document,"revision":revision.to_string(),"backend":backend,"positions":t.mesh.positions,"corner_uvs":t.mesh.corner_uvs,"triangles":t.mesh.triangles,"edges":edges,"triangle_faces":t.triangle_faces.iter().map(|f|f.0.to_string()).collect::<Vec<_>>(),"faces":m.faces.iter().map(|(id,f)|json!({"id":id.0.to_string(),"vertex_count":f.vertices.len(),"hole_count":f.hole_starts.len(),"material":f.material,"quad_diagonal":f.quad_diagonal,"shading":f.shading})).collect::<Vec<_>>(),"edge_count":m.edges.len()});
    snapshot["corner_normals"] = view_normals(normals, options.compact_normals)?;
    if let Some(overlay) = overlay {
        snapshot["overlay"] = overlay;
    }
    if !materials.is_empty() {
        snapshot["viewer"] = crate::view_textures::viewer(materials)?;
    }
    let data = serde_json::to_string(&snapshot)?.replace('<', "\\u003c");
    std::fs::write(
        path,
        include_str!("../assets/viewer.html").replace("__MESH_SNAPSHOT__", &data),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{Operation, Primitive};
    fn primitive(p: Primitive) -> PolyMesh {
        mesh_model::evaluate_reference(
            &mesh_model::plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn normal_dictionary_is_lossless_and_only_used_when_smaller() {
        let a = [0.0, -0.0, 0.12345679];
        let b = [-0.0, 0.0, 0.12345679];
        let normals = vec![[a, b, a]; 32];
        let raw = view_normals(normals.clone(), false).unwrap();
        let compact = view_normals(normals.clone(), true).unwrap();
        assert!(compact.is_object());
        assert!(
            serde_json::to_vec(&compact).unwrap().len() < serde_json::to_vec(&raw).unwrap().len()
        );
        let compact: Value =
            serde_json::from_str(&serde_json::to_string(&compact).unwrap()).unwrap();
        let decoded = compact["indices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|triangle| {
                Value::Array(
                    triangle
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|i| compact["values"][i.as_u64().unwrap() as usize].clone())
                        .collect(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(Value::Array(decoded.clone()), raw);
        let decoded: Vec<[[f32; 3]; 3]> = serde_json::from_value(Value::Array(decoded)).unwrap();
        for (actual, expected) in decoded.iter().flatten().zip(normals.iter().flatten()) {
            assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
        }
        for normals in [
            vec![],
            vec![[[0.0, 0.0, 1.0]; 3]],
            (0..12)
                .map(|i| std::array::from_fn(|j| [i as f32, j as f32, 1.0]))
                .collect(),
        ] {
            assert_eq!(view_normals(normals.clone(), true).unwrap(), json!(normals));
        }
    }

    #[test]
    fn analytic_measurements_and_boundary_loops() {
        let cube = primitive(Primitive::Box { size: [2.; 3] });
        let q = mesh(&cube).unwrap();
        assert_eq!(q["surface_area"], 24.);
        assert!((q["signed_volume"].as_f64().unwrap() - 8.).abs() < 1e-12);
        assert_eq!(q["euler_characteristic"], 2);
        assert_eq!(q["components"], 1);
        assert_eq!(q["boundary_loops"], json!([]));
        assert!(
            q["face_details"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["neighbors"].as_array().unwrap().len() == 4)
        );
        let plane = primitive(Primitive::Plane { size: [2., 3.] });
        let q = mesh(&plane).unwrap();
        assert_eq!(q["surface_area"], 6.);
        assert!(q["signed_volume"].is_null());
        assert_eq!(q["boundary_loops"].as_array().unwrap().len(), 1);
        assert_eq!(q["boundary_loops"][0].as_array().unwrap().len(), 4);
    }
    type MeasurementResult = std::result::Result<Value, (String, Option<Value>)>;
    fn measurement_outcome(
        snapshot: &Value,
        model: &PolyMesh,
        policy: &Value,
        scale: f64,
        order: Option<&Value>,
    ) -> (MeasurementResult, Vec<Value>) {
        let index = mesh_model::spatial::SpatialIndex::new(model).unwrap();
        let mut requests = vec![];
        let result = mesh_model::export_checks::measure(snapshot, policy, scale, order, |request| {
            requests.push(request.clone());
            let vector = |v: &Value| -> [f64; 3] {
                std::array::from_fn(|k| v[k].as_f64().unwrap())
            };
            let hit = if request["command"] == "ray_cast" {
                index.ray_cast(vector(&request["origin"]), vector(&request["direction"]))
            } else {
                index.nearest(vector(&request["point"]))
            }.map_err(|e|e.to_string())?;
            Ok(json!({"document_id":snapshot["document_id"],"revision":snapshot["revision"],"hit":hit}))
        }).map_err(|e|(e.message,e.diagnostic));
        (result, requests)
    }
    #[test]
    fn measurement_snapshot_keeps_genuine_shared_fields_and_identical_gate_outcomes() {
        let mut warped = primitive(Primitive::Plane { size: [2.; 2] });
        let face = *warped.faces.keys().next().unwrap();
        let v = warped.faces[&face].vertices[2];
        warped.vertices.get_mut(&v).unwrap()[2] = 0.5;
        warped.faces.get_mut(&face).unwrap().quad_diagonal =
            Some(mesh_model::QuadDiagonal::OneThree);
        let holed = primitive(Primitive::Profile {
            profile: mesh_model::Profile {
                outer: mesh_model::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [6., 4.],
                },
                holes: vec![mesh_model::ProfileHole {
                    name: "vent".into(),
                    shape: mesh_model::ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [2., 1.],
                    },
                }],
            },
        });
        for mut model in [
            PolyMesh::default(),
            primitive(Primitive::Box { size: [2.; 3] }),
            primitive(Primitive::Plane { size: [2., 3.] }),
            warped,
            holed,
        ] {
            for (&id, f) in &mut model.faces {
                f.corner_uvs[0][0] = -0.;
                model
                    .game_attributes
                    .uv1
                    .insert(id, vec![[-0., 0.75]; f.vertices.len()]);
                model
                    .game_attributes
                    .colors
                    .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
            }
            let d = Document::new(model).unwrap();
            let full = document(&d).unwrap();
            let small = measurement_snapshot(&d).unwrap();
            assert_eq!(small["document_id"], full["document_id"]);
            assert_eq!(small["revision"], full["revision"]);
            assert_eq!(small["mesh"]["vertex_details"], json!(d.mesh().vertices));
            for (key, value) in small["mesh"].as_object().unwrap() {
                assert_eq!(value, &full["mesh"][key], "{key}");
            }
            for key in ["face_details", "edge_details", "game_attributes"] {
                assert!(small["mesh"].get(key).is_none());
                assert!(full["mesh"].get(key).is_some());
            }
            for key in ["program", "outputs", "selections", "components", "can_undo"] {
                assert!(small.get(key).is_none());
                assert!(full.get(key).is_some());
            }
            let policies = [
                json!({"components":full["mesh"]["components"],"euler_characteristic":full["mesh"]["euler_characteristic"],"boundary_loop_count":full["mesh"]["boundary_loops"].as_array().unwrap().len(),"max_triangles":10000}),
                json!({"components":999,"volume":{"outward":true}}),
                json!({"max_triangles":0}),
                json!({"volume":{"outward":true}}),
                json!({"volume":{"min":-1000,"max":1000}}),
                json!({"bounds":{"min":[-1,-1,-1],"max":[1,1,1],"tolerance":0}}),
                json!({"samples":{"ray":{"kind":"ray","origin":[0,0,4],"direction":[0,0,-1],"hit":true,"distance":{"min":0,"max":10}},"nearest":{"kind":"nearest","point":[4,0,0],"distance":{"min":0,"max":10}}}}),
                json!({"samples":{"miss":{"kind":"ray","origin":[100,100,4],"direction":[0,0,-1],"hit":false}}}),
                json!({"components":999,"bounds":{"min":[0,0],"max":[1,1,1],"tolerance":0}}),
            ];
            for policy in &policies {
                for scale in [
                    1.,
                    0.01,
                    0.,
                    -1.,
                    f64::INFINITY,
                    f64::MIN_POSITIVE,
                    f64::MAX,
                ] {
                    assert_eq!(
                        measurement_outcome(&full, d.mesh(), policy, scale, None),
                        measurement_outcome(&small, d.mesh(), policy, scale, None)
                    );
                }
            }
            let policy = &policies[6];
            for order in [
                json!(["nearest", "ray"]),
                json!(["ray", "nearest"]),
                json!(["ray"]),
            ] {
                assert_eq!(
                    measurement_outcome(&full, d.mesh(), policy, 1., Some(&order)),
                    measurement_outcome(&small, d.mesh(), policy, 1., Some(&order))
                );
            }
            // Public malformed-snapshot guards are untouched and still apply to
            // this ordinary-only internal snapshot, with their original order.
            for key in [
                "components",
                "euler_characteristic",
                "triangles",
                "boundary_edges",
                "boundary_loops",
                "signed_volume",
                "bounds",
                "vertex_details",
            ] {
                let mut a = full.clone();
                let mut b = small.clone();
                a["mesh"].as_object_mut().unwrap().remove(key);
                b["mesh"].as_object_mut().unwrap().remove(key);
                assert_eq!(
                    measurement_outcome(&a, d.mesh(), &json!({"max_triangles":10000}), 1., None),
                    measurement_outcome(&b, d.mesh(), &json!({"max_triangles":10000}), 1., None)
                );
            }
            let mut missing = small.clone();
            missing.as_object_mut().unwrap().remove("document_id");
            assert!(
                measurement_outcome(
                    &missing,
                    d.mesh(),
                    &json!({"max_triangles":10000}),
                    1.,
                    None
                )
                .0
                .unwrap_err()
                .0
                .contains("identity")
            );
        }
    }
    #[test]
    fn viewer_preserves_triangle_corner_uvs_across_declared_diagonal_and_seams() {
        let mut model = primitive(Primitive::Box { size: [2.; 3] });
        for (index, face) in model.faces.values_mut().enumerate() {
            face.quad_diagonal = Some(mesh_model::QuadDiagonal::OneThree);
            face.corner_uvs = (0..4)
                .map(|corner| [index as f32 * 10. + corner as f32, corner as f32 * 0.25])
                .collect();
        }
        let triangulated = mesh_model::triangulate(&model).unwrap();
        let path = std::env::temp_dir().join(format!("mesh-uv-export-{}.html", std::process::id()));
        write_mesh_view(
            &model,
            "uv-seams",
            7,
            "reference",
            &path,
            None,
            ViewOptions {
                materials: &BTreeMap::new(),
                compact_normals: false,
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let (_, data) = text.split_once(r#"id="mesh-data">"#).unwrap();
        let (data, _) = data.split_once("</script>").unwrap();
        let snapshot: Value = serde_json::from_str(data).unwrap();
        let uvs: Vec<[[f32; 2]; 3]> =
            serde_json::from_value(snapshot["corner_uvs"].clone()).unwrap();
        assert_eq!(uvs.len(), triangulated.mesh.triangles.len());
        for (index, triangle) in triangulated.mesh.triangles.iter().enumerate() {
            let face = &model.faces[&triangulated.triangle_faces[index]];
            for (corner, &slot) in triangle.iter().enumerate() {
                let vertex = triangulated.vertex_ids[slot as usize];
                let source_corner = face.vertices.iter().position(|&v| v == vertex).unwrap();
                assert_eq!(uvs[index][corner], face.corner_uvs[source_corner]);
            }
        }
        // Shared geometric vertices carry different charts on neighboring faces.
        assert_ne!(uvs[0][0], uvs[2][0]);
        assert_eq!(snapshot["revision"], "7");
        assert_eq!(
            snapshot["triangles"],
            serde_json::to_value(&triangulated.mesh.triangles).unwrap()
        );
        assert_eq!(
            snapshot["triangle_faces"],
            serde_json::to_value(
                triangulated
                    .triangle_faces
                    .iter()
                    .map(|face| face.0.to_string())
                    .collect::<Vec<_>>()
            )
            .unwrap()
        );
    }
    #[test]
    fn export_preserves_large_ids_and_escapes_embedded_json() {
        let source = PolyMesh {
            next_id: (1 << 53) + 1,
            ..PolyMesh::default()
        };
        let model = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &source,
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let d = Document::new(model).unwrap();
        let path = std::env::temp_dir().join(format!("mesh-viewer-{}.html", std::process::id()));
        write_view(&d, "</script><script>alert(1)</script>", &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let data = text
            .split("id=\"mesh-data\">")
            .nth(1)
            .unwrap()
            .split("</script>")
            .next()
            .unwrap();
        assert!(!data.contains('<'));
        let data: Value = serde_json::from_str(data).unwrap();
        assert_eq!(data["revision"], "0");
        assert_eq!(
            data["faces"][0]["id"],
            d.mesh().faces.keys().next().unwrap().0.to_string()
        );
        assert_eq!(data["edges"].as_array().unwrap().len(), 12);
    }
}

#[cfg(test)]
mod shading_export_tests {
    use super::*;
    #[test]
    fn obj_request_defaults_preserve_polygon_model_coordinates() {
        use crate::protocol::{ObjUnits, Request};
        let request: Request =
            serde_json::from_value(json!({"command":"export_obj", "path":"model.obj"})).unwrap();
        match request {
            Request::ExportObj {
                triangulated,
                units,
                metres_per_model_unit,
                ..
            } => {
                assert!(!triangulated);
                assert!(matches!(units, ObjUnits::Model));
                assert_eq!(metres_per_model_unit, 1.0);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn physical_triangulated_obj_preserves_kernel_corners_and_scales_to_metres() {
        use crate::protocol::ObjUnits;
        let imported = mesh_model::obj::import_obj(
            "v 0 0 0\nv 2000 0 0\nv 2000 1000 0\nv 1000 500 0\nv 0 1000 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0.5 0.5\nvt 0 1\nusemtl panel\nf 1/1 2/2 3/3 4/4 5/5\n",
            &Default::default(),
            1,
        ).unwrap();
        let mesh = imported.mesh;
        let path = std::env::temp_dir().join(format!("physical-obj-{}.obj", std::process::id()));
        write_obj_with_options(&mesh, &path, true, ObjUnits::Metres, 0.001).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# units metres; metres_per_model_unit 0.001"));
        assert!(text.contains("v 2 1 0\n"));
        assert_eq!(
            text.lines().filter(|line| line.starts_with("vt ")).count(),
            5
        );
        let slots = mesh
            .vertices
            .keys()
            .enumerate()
            .map(|(i, &id)| (id, i + 1))
            .collect::<BTreeMap<_, _>>();
        let face = mesh.faces.values().next().unwrap();
        assert!(text.contains(&format!("usemtl material_{}", face.material)));
        let expected = mesh_model::face_triangles(&mesh, face).unwrap();
        let actual = text
            .lines()
            .filter(|line| line.starts_with("f "))
            .map(|line| {
                line.split_whitespace()
                    .skip(1)
                    .map(|corner| {
                        corner
                            .split('/')
                            .map(|n| n.parse::<usize>().unwrap())
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(actual.len(), expected.len());
        for (i, triangle) in expected.iter().enumerate() {
            assert_eq!(actual[i].len(), 3);
            for (j, &corner) in triangle.iter().enumerate() {
                assert_eq!(
                    actual[i][j],
                    vec![slots[&face.vertices[corner]], corner + 1, i * 3 + j + 1]
                );
            }
        }
        let actual_normals = text
            .lines()
            .filter(|line| line.starts_with("vn "))
            .map(|line| {
                line.split_whitespace()
                    .skip(1)
                    .map(|n| n.parse::<f32>().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let expected_normals = mesh_model::shading::corner_normals(&mesh).unwrap();
        assert_eq!(
            actual_normals,
            expected_normals
                .iter()
                .flatten()
                .map(|n| n.to_vec())
                .collect::<Vec<_>>()
        );
        let retained = text.clone();
        for scale in [
            0.0,
            -1.0,
            f64::INFINITY,
            f64::NAN,
            f64::MAX,
            f64::MIN_POSITIVE / 2.0,
        ] {
            // Include a unit-sized vertex for the underflow case.
            let mut tested_mesh = mesh.clone();
            *tested_mesh.vertices.values_mut().next().unwrap() = [1.0, 0.0, 0.0];
            assert!(
                write_obj_with_options(&tested_mesh, &path, true, ObjUnits::Metres, scale).is_err()
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), retained);
        }
        assert!(write_obj_with_options(&mesh, &path, true, ObjUnits::Model, 0.001).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn obj_and_viewer_use_derived_normals_and_declared_diagonal() {
        use mesh_model::*;
        let mut mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = *mesh.faces.keys().next().unwrap();
        let v = mesh.faces[&face].vertices[2];
        mesh.vertices.get_mut(&v).unwrap()[2] = 0.5;
        mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        mesh.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
        let stem = format!("mesh-shading-export-{}", std::process::id());
        let obj = std::env::temp_dir().join(format!("{stem}.obj"));
        let html = std::env::temp_dir().join(format!("{stem}.html"));
        write_obj(&mesh, &obj).unwrap();
        let text = std::fs::read_to_string(&obj).unwrap();
        assert_eq!(text.lines().filter(|s| s.starts_with("f ")).count(), 2);
        assert_eq!(text.lines().filter(|s| s.starts_with("vn ")).count(), 6);
        assert!(text.lines().filter(|s| s.starts_with("f ")).all(|s| {
            s.split_whitespace()
                .skip(1)
                .all(|s| s.matches('/').count() == 2)
        }));
        let expected_normals = mesh_model::shading::corner_normals(&mesh).unwrap();
        let document = Document::new(mesh).unwrap();
        write_view(&document, "test", &html).unwrap();
        let text = std::fs::read_to_string(&html).unwrap();
        let (_, data) = text.split_once(r#"id="mesh-data">"#).unwrap();
        let (data, _) = data.split_once("</script>").unwrap();
        let snapshot: Value = serde_json::from_str(data).unwrap();
        let normals: Vec<[[f32; 3]; 3]> =
            serde_json::from_value(snapshot["corner_normals"].clone()).unwrap();
        assert_eq!(normals, expected_normals);
        assert_eq!(
            normals.len(),
            snapshot["triangles"].as_array().unwrap().len()
        );
        std::fs::remove_file(obj).unwrap();
        std::fs::remove_file(html).unwrap();
        let cube = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let obj = std::env::temp_dir().join(format!("{stem}-cube.obj"));
        write_obj(&cube, &obj).unwrap();
        let text = std::fs::read_to_string(&obj).unwrap();
        assert_eq!(text.lines().filter(|s| s.starts_with("f ")).count(), 6);
        std::fs::remove_file(obj).unwrap();
    }
}
