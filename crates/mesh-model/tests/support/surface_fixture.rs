#![allow(dead_code)]
use mesh_model::*;
use std::collections::BTreeSet;
pub fn fixture(oblique: bool) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    for (i, mut p) in [[-1., 0., 0.], [0., 0., 0.], [0., 1., 0.], [1., 0., 1.]]
        .into_iter()
        .enumerate()
    {
        if oblique {
            let [x, y, z] = p;
            p = [
                0.8 * x - 0.36 * y + 0.48 * z,
                0.6 * x + 0.48 * y - 0.64 * z,
                0.8 * y + 0.6 * z,
            ];
        }
        mesh.vertices.insert(VertexId(i as u64 + 1), p);
    }
    for (id, ids) in [
        (FaceId(5), vec![VertexId(1), VertexId(2), VertexId(3)]),
        (FaceId(6), vec![VertexId(2), VertexId(4), VertexId(3)]),
    ] {
        let offset = if id.0 == 5 { 0. } else { 10. };
        let uv = ids
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] + offset, p[1] - offset]
            })
            .collect::<Vec<_>>();
        mesh.game_attributes
            .uv1
            .insert(id, uv.iter().map(|p| [p[0] + 2., p[1] + 3.]).collect());
        mesh.game_attributes.colors.insert(
            id,
            ids.iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [0.5 + p[0] * 0.1, 0.5 + p[1] * 0.1, 0.5 + p[2] * 0.1, 1.]
                })
                .collect(),
        );
        mesh.faces.insert(
            id,
            PolyFace {
                vertices: ids,
                corner_uvs: uv,
                material: id.0 as u32,
                quad_diagonal: None,
                shading: FaceShading::Smooth,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    mesh.next_id = 7;
    let edges = mesh
        .faces
        .values()
        .flat_map(|f| {
            (0..3).map(|i| {
                let mut e = [f.vertices[i], f.vertices[(i + 1) % 3]];
                e.sort();
                e
            })
        })
        .collect::<BTreeSet<_>>();
    for vertices in edges {
        let id = EdgeId(mesh.next_id);
        mesh.next_id += 1;
        mesh.edges.insert(
            id,
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.25,
            },
        );
    }
    validate(&mesh).unwrap();
    mesh
}
pub fn across() -> surface_trace::Params {
    surface_trace::Params {
        spans: vec![surface_trace::Span {
            route: vec![FaceId(5), FaceId(6)],
            start: [0.5, 0., 0.5],
            end: [0., 0.5, 0.5],
        }],
        closed: false,
        mark_seam: true,
    }
}
pub fn local() -> surface_trace::Params {
    surface_trace::Params {
        spans: vec![surface_trace::Span {
            route: vec![FaceId(5)],
            start: [0.6, 0.3, 0.1],
            end: [0.1, 0.3, 0.6],
        }],
        closed: false,
        mark_seam: false,
    }
}
