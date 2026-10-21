#![forbid(unsafe_code)]
//! Independent face-oriented CPU split reference. No GPU dependency.
pub use mesh_core::orient2d;
pub mod prepared;
use mesh_core::{
    KernelError, Mesh, SplitRequest, interpolate, validate_mesh, validate_split_requests,
};

pub fn split_edges(mesh: &Mesh, requests: &[SplitRequest]) -> Result<Mesh, KernelError> {
    validate_split_requests(mesh, requests)?;
    let mut out = mesh.clone();
    out.positions.extend(requests.iter().map(|r| {
        interpolate(
            mesh.positions[r.edge[0] as usize],
            mesh.positions[r.edge[1] as usize],
            r.t,
        )
    }));
    for (fi, tri) in mesh.triangles.iter().enumerate() {
        for (ri, r) in requests.iter().enumerate() {
            if !r.edge.iter().all(|v| tri.contains(v)) {
                continue;
            }
            let k = (0..3)
                .find(|&k| r.edge.contains(&tri[k]) && r.edge.contains(&tri[(k + 1) % 3]))
                .unwrap();
            let (a, b, c) = (k, (k + 1) % 3, (k + 2) % 3);
            let uv = mesh.corner_uvs[fi];
            let (ua, ub) = if tri[a] == r.edge[0] {
                (uv[a], uv[b])
            } else {
                (uv[b], uv[a])
            };
            let mid = interpolate(ua, ub, r.t);
            let v = (mesh.positions.len() + ri) as u32;
            out.triangles[fi] = [tri[a], v, tri[c]];
            out.corner_uvs[fi] = [uv[a], mid, uv[c]];
            out.triangles.push([v, tri[b], tri[c]]);
            out.corner_uvs.push([mid, uv[b], uv[c]]);
        }
    }
    validate_mesh(&out)?;
    Ok(out)
}
/// Unit-spaced XY grid, CCW +Z faces. Each cell uses [bl,br,tr], [bl,tr,tl].
/// Convenience fixture constructor; panics when `try_grid` rejects dimensions.
/// Zero dimensions produce an empty mesh.
pub fn grid(nx: u32, ny: u32) -> Mesh {
    try_grid(nx, ny).expect("unsupported grid dimensions")
}
/// Checked fixture allocation: at most 10 million cells and exact integer f32 coordinates.
pub fn try_grid(nx: u32, ny: u32) -> Result<Mesh, KernelError> {
    if nx == 0 || ny == 0 {
        return Ok(Mesh {
            positions: vec![],
            triangles: vec![],
            corner_uvs: vec![],
        });
    }
    let vertices = (nx as u64 + 1).checked_mul(ny as u64 + 1);
    let cells = (nx as u64) * (ny as u64);
    if nx > 1 << 24
        || ny > 1 << 24
        || cells > 10_000_000
        || vertices.is_none_or(|n| n > u32::MAX as u64 || n > usize::MAX as u64)
    {
        return Err(KernelError::InvalidMesh(
            "grid exceeds exact-coordinate or 10-million-cell fixture budget".into(),
        ));
    }
    let mut m = Mesh {
        positions: vec![],
        triangles: vec![],
        corner_uvs: vec![],
    };
    for y in 0..=ny {
        for x in 0..=nx {
            m.positions.push([x as f32, y as f32, 0.0]);
        }
    }
    for y in 0..ny {
        for x in 0..nx {
            let bl = y * (nx + 1) + x;
            let br = bl + 1;
            let tl = bl + nx + 1;
            let tr = tl + 1;
            for t in [[bl, br, tr], [bl, tr, tl]] {
                m.corner_uvs.push(t.map(|v| {
                    let p = m.positions[v as usize];
                    [p[0] / nx as f32, p[1] / ny as f32]
                }));
                m.triangles.push(t);
            }
        }
    }
    Ok(m)
}
/// Shared geometric diagonal [0,3] with deliberately discontinuous face-local UVs.
pub fn seam_fixture() -> Mesh {
    let mut m = grid(1, 1);
    m.corner_uvs[1] = [[10.0, 10.0], [20.0, 20.0], [10.0, 20.0]];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_child_and_grid_limits() {
        let m = grid(1, 1);
        assert!(
            split_edges(
                &m,
                &[SplitRequest {
                    edge: [0, 1],
                    t: f32::from_bits(1)
                }]
            )
            .is_ok()
        );
        let mut m = m;
        m.positions[0] = [1.0, 0.0, 0.0];
        m.positions[1] = [f32::from_bits(1.0f32.to_bits() + 1), 0.0, 0.0];
        assert!(
            split_edges(
                &m,
                &[SplitRequest {
                    edge: [0, 1],
                    t: 0.5
                }]
            )
            .is_err()
        );
        assert!(try_grid(u32::MAX, u32::MAX).is_err());
        assert!(try_grid((1 << 24) + 1, 1).is_err());
        assert!(try_grid(0, u32::MAX).unwrap().positions.is_empty());
    }
    #[test]
    fn interior_split_preserves_seam_and_order() {
        let m = seam_fixture();
        let out = split_edges(
            &m,
            &[SplitRequest {
                edge: [0, 3],
                t: 0.25,
            }],
        )
        .unwrap();
        assert_eq!(out.positions[4], [0.25, 0.25, 0.0]);
        assert_eq!(
            out.triangles,
            vec![[3, 4, 1], [0, 4, 2], [4, 0, 1], [4, 3, 2]]
        );
        assert_eq!(out.corner_uvs[0][1], [0.25, 0.25]);
        assert_eq!(out.corner_uvs[1][1], [12.5, 12.5]);
        assert_eq!(split_edges(&m, &[]).unwrap(), m);
    }
    #[test]
    fn reversed_request_is_equivalent() {
        let m = seam_fixture();
        assert_eq!(
            split_edges(
                &m,
                &[SplitRequest {
                    edge: [0, 3],
                    t: 0.25
                }]
            )
            .unwrap(),
            split_edges(
                &m,
                &[SplitRequest {
                    edge: [3, 0],
                    t: 0.75
                }]
            )
            .unwrap()
        );
    }
    #[test]
    fn conflicts_and_invalid_requests_reject_atomically() {
        let m = grid(2, 2);
        let before = m.clone();
        for rs in [
            vec![SplitRequest {
                edge: [0, 1],
                t: 0.0,
            }],
            vec![SplitRequest {
                edge: [0, 8],
                t: 0.5,
            }],
            vec![
                SplitRequest {
                    edge: [0, 1],
                    t: 0.5,
                },
                SplitRequest {
                    edge: [1, 4],
                    t: 0.5,
                },
            ],
            vec![
                SplitRequest {
                    edge: [0, 1],
                    t: 0.5,
                },
                SplitRequest {
                    edge: [1, 0],
                    t: 0.5,
                },
            ],
        ] {
            assert!(split_edges(&m, &rs).is_err());
        }
        assert_eq!(m, before);
    }
    #[test]
    fn disjoint_batch_preserves_untouched_faces() {
        let m = grid(3, 2);
        let o = split_edges(
            &m,
            &[
                SplitRequest {
                    edge: [0, 1],
                    t: 0.3,
                },
                SplitRequest {
                    edge: [10, 11],
                    t: 0.6,
                },
            ],
        )
        .unwrap();
        assert_eq!(o.triangles.len(), m.triangles.len() + 2);
        for i in 1..10 {
            assert_eq!(o.triangles[i], m.triangles[i]);
            assert_eq!(o.corner_uvs[i], m.corner_uvs[i]);
        }
    }
    #[test]
    fn exact_adversaries() {
        let next = f32::from_bits(2.0f32.to_bits() + 1);
        assert_eq!(orient2d([0.0, 0.0], [1.0, 1.0], [2.0, next]).unwrap(), 1);
        assert_eq!(orient2d([0.0, 0.0], [2.0, next], [1.0, 1.0]).unwrap(), -1);
        assert_eq!(orient2d([-0.0, 0.0], [0.0, -0.0], [1.0, 1.0]).unwrap(), 0);
        let tiny = f32::from_bits(1);
        assert_eq!(orient2d([0.0, 0.0], [tiny, 0.0], [0.0, tiny]).unwrap(), 1);
        assert_eq!(
            orient2d([f32::MAX, 0.0], [0.0, f32::MAX], [-f32::MAX, 0.0]).unwrap(),
            1
        );
        assert!(orient2d([f32::NAN, 0.0], [0.0, 0.0], [1.0, 1.0]).is_err());
    }
    #[test]
    fn bad_topology_rejected() {
        let mut m = grid(1, 1);
        m.triangles[1].swap(0, 1);
        assert!(validate_mesh(&m).is_err());
        let mut m = grid(1, 1);
        m.positions.push([3.0, 3.0, 3.0]);
        assert!(validate_mesh(&m).is_err());
        let mut m = grid(1, 1);
        m.triangles[1] = m.triangles[0];
        assert!(validate_mesh(&m).is_err());
        let m = Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [-1.0, 0.0, 0.0],
                [0.0, -1.0, 0.0],
            ],
            triangles: vec![[0, 1, 2], [0, 3, 4]],
            corner_uvs: vec![[[0.0; 2]; 3]; 2],
        };
        assert!(validate_mesh(&m).is_err());
    }
    #[test]
    fn conversion_policy() {
        assert_eq!(mesh_core::checked_f32(0.5, 1.0, 0.0).unwrap(), 0.5);
        assert!(mesh_core::checked_f32(0.1, 1.0, 0.0).is_err());
        assert!(mesh_core::checked_f32(2.0, 1.0, 1.0).is_err());
    }
}
