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
pub fn mesh(m: &PolyMesh) -> Result<Value> {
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
    let faces = m.faces.iter().map(|(&id,f)| -> Result<Value> { Ok(json!({"id":id,"vertices":f.vertices,"hole_starts":f.hole_starts,"hole_names":f.hole_names,"quad_diagonal":f.quad_diagonal,"shading":f.shading,"normal":normal(m,id)?,"material":f.material,"corner_uvs":f.corner_uvs,"neighbors":neighbors[&id]})) }).collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"vertices":m.vertices.len(),"edges":m.edges.len(),"faces":m.faces.len(),"triangles":t.mesh.triangles.len(),"boundary_edges":boundary_edges,"boundary_loops":boundary_loops,"components":components,"euler_characteristic":m.vertices.len() as i64-m.edges.len() as i64+m.faces.values().map(|f|1-f.hole_starts.len() as i64).sum::<i64>(),"bounds":bounds,"surface_area":area,"signed_volume":if boundary_edges==0 {Some(volume)} else {None},"face_details":faces,"edge_details":m.edges,"vertex_details":m.vertices,"game_attributes":m.game_attributes}),
    )
}
pub fn document(d: &Document) -> Result<Value> {
    Ok(
        json!({"document_id":d.id(),"revision":d.revision(),"mesh":mesh(d.mesh())?,"components":d.content().components,"selections":d.content().selections,"outputs":d.content().outputs,"program":d.content().program.as_ref().map(|p| &p.definition),"can_undo":d.can_undo(),"can_redo":d.can_redo(),"history_base_revision":d.history_base_revision(),"retired_request_count":d.retired_request_count()}),
    )
}
pub fn write_obj(m: &PolyMesh, path: &Path) -> Result<()> {
    if !m.game_attributes.is_empty() {
        return Err("OBJ cannot preserve UV1/colors; use export_glb or native save".into());
    }
    mesh_model::validate(m)?;
    let slots = m
        .vertices
        .keys()
        .enumerate()
        .map(|(i, &id)| (id, i + 1))
        .collect::<BTreeMap<_, _>>();
    let mut text = String::from(
        "# Owned mesh kernel; polygon OBJ; corner UVs and material groups preserved\n",
    );
    for p in m.vertices.values() {
        writeln!(text, "v {} {} {}", p[0], p[1], p[2])?;
    }
    for f in m.faces.values() {
        for uv in &f.corner_uvs {
            writeln!(text, "vt {} {}", uv[0], uv[1])?;
        }
    }
    let normals = mesh_model::shading::corner_normals(m)?;
    for triangle in &normals {
        for n in triangle {
            writeln!(text, "vn {} {} {}", n[0], n[1], n[2])?;
        }
    }
    let mut corner = 1;
    let mut triangle_offset = 0;
    for (id, f) in &m.faces {
        writeln!(text, "# logical_face {}", id.0)?;
        writeln!(text, "usemtl material_{}", f.material)?;
        let triangles = mesh_model::face_triangles(m, f)?;
        let mut normal_slots = BTreeMap::new();
        for (i, triangle) in triangles.iter().enumerate() {
            for (k, &corner) in triangle.iter().enumerate() {
                normal_slots
                    .entry(corner)
                    .or_insert((triangle_offset + i) * 3 + k + 1);
            }
        }
        if f.hole_starts.is_empty() && f.quad_diagonal.is_none() {
            write!(text, "f")?;
            for (k, v) in f.vertices.iter().enumerate() {
                write!(text, " {}/{}/{}", slots[v], corner + k, normal_slots[&k])?;
            }
            writeln!(text)?;
        } else {
            writeln!(
                text,
                "# logical face triangulated to preserve holes/declared diagonal; {} holes",
                f.hole_starts.len()
            )?;
            for (i, triangle) in triangles.iter().enumerate() {
                write!(text, "f")?;
                for (j, &k) in triangle.iter().enumerate() {
                    write!(
                        text,
                        " {}/{}/{}",
                        slots[&f.vertices[k]],
                        corner + k,
                        (triangle_offset + i) * 3 + j + 1
                    )?;
                }
                writeln!(text)?;
            }
        }
        corner += f.vertices.len();
        triangle_offset += triangles.len();
    }
    std::fs::write(path, text)?;
    Ok(())
}
pub fn write_view(d: &Document, backend: &str, path: &Path) -> Result<()> {
    write_mesh_view(d.mesh(), d.id(), d.revision(), backend, path, None)
}
pub fn write_mesh_view(
    m: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
    path: &Path,
    overlay: Option<Value>,
) -> Result<()> {
    let t = mesh_model::triangulate(m)?;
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
    let mut snapshot = json!({"document":document,"revision":revision.to_string(),"backend":backend,"positions":t.mesh.positions,"corner_normals":mesh_model::shading::corner_normals(m)?,"triangles":t.mesh.triangles,"edges":edges,"triangle_faces":t.triangle_faces.iter().map(|f|f.0.to_string()).collect::<Vec<_>>(),"faces":m.faces.iter().map(|(id,f)|json!({"id":id.0.to_string(),"vertex_count":f.vertices.len(),"hole_count":f.hole_starts.len(),"material":f.material,"quad_diagonal":f.quad_diagonal,"shading":f.shading})).collect::<Vec<_>>(),"edge_count":m.edges.len()});
    if let Some(overlay) = overlay {
        snapshot["overlay"] = overlay;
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
        let document = Document::new(mesh).unwrap();
        write_view(&document, "test", &html).unwrap();
        let text = std::fs::read_to_string(&html).unwrap();
        assert!(text.contains("\"corner_normals\""));
        assert!(text.contains("snapshot.corner_normals[i][k]"));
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
