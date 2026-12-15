//! Frozen, deterministic LOD sources. Coordinates are authored in metres.
//!
//! These sources and their displacement limits are fixed before any reduction.
//! The limit is a cluster-displacement budget, not a surface-distance guarantee.
use mesh_model::{
    EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, PolyMesh, VertexId, game::derived::LodMethod,
};
use std::collections::BTreeSet;

pub struct Fixture {
    pub name: &'static str,
    pub mesh: PolyMesh,
    pub method: LodMethod,
    pub max_error: f32,
    pub description: &'static str,
}

pub fn fixtures() -> Vec<Fixture> {
    [
        (
            "curved_pod",
            curved_pod(),
            LodMethod::Qem,
            "240 triangles; ten 12-sided elliptical rings plus two poles; asymmetric tapered canister with a gently bent axis; smooth shading, one cylindrical UV0 meridian seam, continuous UV1 and vertex-color accent; no crease or material boundary",
        ),
        (
            "hard_surface_housing",
            hard_surface_housing(),
            LodMethod::QuadAware,
            "432 triangles from 192 logical quads and 48 cap triangles; seven axial stations, 8 chamfer-profile corners subdivided 3 times, two coplanar inset cap rings; authored crease/UV island boundaries, three materials, continuous UV1 and per-material colors",
        ),
    ]
    .into_iter()
    .map(|(name, mesh, method, description)| {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for point in mesh.vertices.values() {
            for axis in 0..3 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        let diagonal = (0..3)
            .map(|axis| (f64::from(max[axis]) - f64::from(min[axis])).powi(2))
            .sum::<f64>()
            .sqrt();
        Fixture {
            name,
            mesh,
            method,
            max_error: (0.10 * diagonal) as f32,
            description,
        }
    })
    .collect()
}

fn alloc(mesh: &mut PolyMesh) -> u64 {
    let id = mesh.next_id;
    mesh.next_id += 1;
    id
}

fn vertex(mesh: &mut PolyMesh, point: [f32; 3]) -> VertexId {
    let id = VertexId(alloc(mesh));
    mesh.vertices.insert(id, point);
    id
}

fn face(
    mesh: &mut PolyMesh,
    vertices: &[VertexId],
    uv0: &[[f32; 2]],
    material: u32,
    shading: FaceShading,
    curved: bool,
) {
    let id = FaceId(alloc(mesh));
    let uv1 = vertices
        .iter()
        .map(|v| {
            let p = mesh.vertices[v];
            [(p[0] + 2.0) / 4.0, (p[1] + p[2] + 2.0) / 4.0]
        })
        .collect();
    let colors = vertices
        .iter()
        .map(|v| {
            if curved {
                let t = (mesh.vertices[v][0] + 1.85) / 3.53;
                [0.18 + 0.35 * t, 0.52, 0.68 - 0.25 * t, 1.0]
            } else {
                match material {
                    0 => [0.28, 0.34, 0.39, 1.0],
                    1 => [0.08, 0.10, 0.12, 1.0],
                    _ => [0.72, 0.42, 0.08, 1.0],
                }
            }
        })
        .collect();
    mesh.faces.insert(
        id,
        PolyFace {
            vertices: vertices.to_vec(),
            corner_uvs: uv0.to_vec(),
            material,
            shading,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    mesh.game_attributes.uv1.insert(id, uv1);
    mesh.game_attributes.colors.insert(id, colors);
}

fn key(a: VertexId, b: VertexId) -> [VertexId; 2] {
    if a < b { [a, b] } else { [b, a] }
}

fn edges(mesh: &mut PolyMesh, seams: &BTreeSet<[VertexId; 2]>, creases: &BTreeSet<[VertexId; 2]>) {
    let mut pairs = BTreeSet::new();
    for f in mesh.faces.values() {
        for i in 0..f.vertices.len() {
            pairs.insert(key(f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]));
        }
    }
    for pair in pairs {
        let id = EdgeId(alloc(mesh));
        mesh.edges.insert(
            id,
            PolyEdge {
                vertices: pair,
                seam: seams.contains(&pair),
                crease: if creases.contains(&pair) { 1.0 } else { 0.0 },
            },
        );
    }
}

fn curved_pod() -> PolyMesh {
    let mut mesh = PolyMesh::default();
    // Frozen axial stations (x, radius). The z radius is 72% of the y radius.
    let stations: [(f64, f64); 10] = [
        (-1.75, 0.24),
        (-1.50, 0.52),
        (-1.15, 0.72),
        (-0.75, 0.82),
        (-0.30, 0.86),
        (0.20, 0.84),
        (0.65, 0.74),
        (1.05, 0.56),
        (1.38, 0.32),
        (1.60, 0.12),
    ];
    let center_z = |x: f64| 0.08 * x * x;
    let mut rings = Vec::new();
    for (x, radius) in stations {
        let ring = (0..12)
            .map(|j| {
                let angle = std::f64::consts::TAU * j as f64 / 12.0;
                vertex(
                    &mut mesh,
                    [
                        x as f32,
                        (radius * angle.cos()) as f32,
                        (center_z(x) + 0.72 * radius * angle.sin()) as f32,
                    ],
                )
            })
            .collect::<Vec<_>>();
        rings.push(ring);
    }
    let left = vertex(&mut mesh, [-1.85, 0.0, center_z(-1.85) as f32]);
    let right = vertex(&mut mesh, [1.68, 0.0, center_z(1.68) as f32]);
    let uv = |r: usize, j: usize| [j as f32 / 12.0, ((stations[r].0 + 1.85) / 3.53) as f32];
    for r in 0..9 {
        for j in 0..12 {
            let next = (j + 1) % 12;
            face(
                &mut mesh,
                &[rings[r][j], rings[r][next], rings[r + 1][next]],
                &[uv(r, j), uv(r, j + 1), uv(r + 1, j + 1)],
                0,
                FaceShading::Smooth,
                true,
            );
            face(
                &mut mesh,
                &[rings[r][j], rings[r + 1][next], rings[r + 1][j]],
                &[uv(r, j), uv(r + 1, j + 1), uv(r + 1, j)],
                0,
                FaceShading::Smooth,
                true,
            );
        }
    }
    for j in 0..12 {
        let next = (j + 1) % 12;
        face(
            &mut mesh,
            &[left, rings[0][next], rings[0][j]],
            &[[0.5, 0.0], uv(0, j + 1), uv(0, j)],
            0,
            FaceShading::Smooth,
            true,
        );
        face(
            &mut mesh,
            &[right, rings[9][j], rings[9][next]],
            &[[0.5, 1.0], uv(9, j), uv(9, j + 1)],
            0,
            FaceShading::Smooth,
            true,
        );
    }
    let mut seams = BTreeSet::from([key(left, rings[0][0]), key(right, rings[9][0])]);
    for r in 0..9 {
        seams.insert(key(rings[r][0], rings[r + 1][0]));
    }
    edges(&mut mesh, &seams, &BTreeSet::new());
    mesh
}

fn hard_surface_housing() -> PolyMesh {
    let mut mesh = PolyMesh::default();
    // A 3m-long equipment housing. End bevels reduce the profile by 14%.
    let stations: [(f64, f64); 7] = [
        (-1.50, 0.86),
        (-1.35, 1.0),
        (-0.75, 1.0),
        (0.0, 1.0),
        (0.75, 1.0),
        (1.35, 1.0),
        (1.50, 0.86),
    ];
    // Counterclockwise in the yz plane, with 0.18m corner chamfers.
    let profile: [[f64; 2]; 8] = [
        [0.72, 0.62],
        [-0.72, 0.62],
        [-0.90, 0.44],
        [-0.90, -0.44],
        [-0.72, -0.62],
        [0.72, -0.62],
        [0.90, -0.44],
        [0.90, 0.44],
    ];
    let subdivided = (0..24)
        .map(|j| {
            let a = profile[j / 3];
            let b = profile[(j / 3 + 1) % 8];
            let t = (j % 3) as f64 / 3.0;
            [a[0] * (1.0 - t) + b[0] * t, a[1] * (1.0 - t) + b[1] * t]
        })
        .collect::<Vec<_>>();
    let mut rings = Vec::new();
    for (x, scale) in stations {
        rings.push(
            subdivided
                .iter()
                .map(|p| {
                    vertex(
                        &mut mesh,
                        [x as f32, (scale * p[0]) as f32, (scale * p[1]) as f32],
                    )
                })
                .collect::<Vec<_>>(),
        );
    }
    for r in 0..6 {
        for j in 0..24 {
            let next = (j + 1) % 24;
            let u0 = ((stations[r].0 + 1.5) / 3.0) as f32;
            let u1 = ((stations[r + 1].0 + 1.5) / 3.0) as f32;
            let v0 = (j % 3) as f32 / 3.0;
            let v1 = (j % 3 + 1) as f32 / 3.0;
            let material = if r == 0 || r == 5 { 1 } else { 0 };
            face(
                &mut mesh,
                &[
                    rings[r][j],
                    rings[r][next],
                    rings[r + 1][next],
                    rings[r + 1][j],
                ],
                &[[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                material,
                FaceShading::Flat,
                false,
            );
        }
    }
    for r in [0, 6] {
        let (x, scale) = stations[r];
        let inset = subdivided
            .iter()
            .map(|p| {
                vertex(
                    &mut mesh,
                    [
                        x as f32,
                        (0.5 * scale * p[0]) as f32,
                        (0.5 * scale * p[1]) as f32,
                    ],
                )
            })
            .collect::<Vec<_>>();
        let center = vertex(&mut mesh, [x as f32, 0.0, 0.0]);
        for j in 0..24 {
            let next = (j + 1) % 24;
            let mut annulus = vec![rings[r][j], rings[r][next], inset[next], inset[j]];
            let mut fan = vec![center, inset[j], inset[next]];
            if r == 0 {
                annulus.reverse();
                fan.reverse();
            }
            for vertices in [annulus, fan] {
                let uv0 = vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [p[1] / 1.8 + 0.5, p[2] / 1.24 + 0.5]
                    })
                    .collect::<Vec<_>>();
                face(&mut mesh, &vertices, &uv0, 2, FaceShading::Flat, false);
            }
        }
    }
    let mut creases = BTreeSet::new();
    for r in 0..6 {
        for j in (0..24).step_by(3) {
            creases.insert(key(rings[r][j], rings[r + 1][j]));
        }
    }
    for r in [0, 1, 5, 6] {
        for j in 0..24 {
            creases.insert(key(rings[r][j], rings[r][(j + 1) % 24]));
        }
    }
    // UV seams follow facet boundaries and the end/bevel material interfaces.
    edges(&mut mesh, &creases, &creases);
    mesh
}
