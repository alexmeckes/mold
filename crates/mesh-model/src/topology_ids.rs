//! Common constructors/subdivision reserve disjoint ranges for entity kinds.
//! Sorted map extrema can prove global ID uniqueness without a temporary set.
use crate::PolyMesh;
use std::cmp::Ordering;
#[cfg(test)]
use std::collections::BTreeSet;
fn disjoint(ranges: &[Option<(u64, u64)>; 3]) -> bool {
    (0..3).all(|i| {
        (i + 1..3).all(|j| match (ranges[i], ranges[j]) {
            (Some(a), Some(b)) => a.1 < b.0 || b.1 < a.0,
            _ => true,
        })
    })
}
pub(super) fn valid(mesh: &PolyMesh) -> bool {
    let ranges = [
        mesh.vertices
            .first_key_value()
            .zip(mesh.vertices.last_key_value())
            .map(|((a, _), (b, _))| (a.0, b.0)),
        mesh.faces
            .first_key_value()
            .zip(mesh.faces.last_key_value())
            .map(|((a, _), (b, _))| (a.0, b.0)),
        mesh.edges
            .first_key_value()
            .zip(mesh.edges.last_key_value())
            .map(|((a, _), (b, _))| (a.0, b.0)),
    ];
    if ranges
        .iter()
        .flatten()
        .any(|&(low, high)| low == 0 || high >= mesh.next_id)
    {
        return false;
    }
    // Within one BTreeMap keys are unique and sorted. Strictly disjoint closed
    // intervals prove no cross-kind duplicate; extrema also prove every bound.
    // No ID arithmetic, allocation, or assumption about entity-kind order.
    if disjoint(&ranges) {
        return true;
    }
    // Interleaving ranges still contain sorted keys. Merge each overlapping
    // pair until an equal ID is found or one iterator is exhausted.
    let vertices = || mesh.vertices.keys().map(|v| v.0);
    let faces = || mesh.faces.keys().map(|f| f.0);
    let edges = || mesh.edges.keys().map(|e| e.0);
    distinct_pair(ranges[0], ranges[1], vertices(), faces())
        && distinct_pair(ranges[0], ranges[2], vertices(), edges())
        && distinct_pair(ranges[1], ranges[2], faces(), edges())
}

fn distinct_pair(
    left_range: Option<(u64, u64)>,
    right_range: Option<(u64, u64)>,
    left: impl Iterator<Item = u64>,
    right: impl Iterator<Item = u64>,
) -> bool {
    let (Some((a, b)), Some((c, d))) = (left_range, right_range) else {
        return true;
    };
    if b < c || d < a {
        return true;
    }
    let (mut left, mut right) = (left.peekable(), right.peekable());
    while let (Some(x), Some(y)) = (left.peek(), right.peek()) {
        match x.cmp(y) {
            Ordering::Less => {
                left.next();
            }
            Ordering::Greater => {
                right.next();
            }
            Ordering::Equal => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, VertexId};
    fn mesh(v: &[u64], f: &[u64], e: &[u64], next: u64) -> PolyMesh {
        let mut m = PolyMesh {
            next_id: next,
            ..PolyMesh::default()
        };
        for &id in v {
            m.vertices.insert(VertexId(id), [0.; 3]);
        }
        for &id in f {
            m.faces.insert(
                FaceId(id),
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: vec![],
                    corner_uvs: vec![],
                    material: 0,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
        }
        for &id in e {
            m.edges.insert(
                EdgeId(id),
                PolyEdge {
                    vertices: [VertexId(1), VertexId(2)],
                    seam: false,
                    crease: 0.,
                },
            );
        }
        m
    }
    fn original(m: &PolyMesh) -> bool {
        let mut ids = BTreeSet::new();
        for id in m
            .vertices
            .keys()
            .map(|v| v.0)
            .chain(m.faces.keys().map(|v| v.0))
            .chain(m.edges.keys().map(|v| v.0))
        {
            if id == 0 || id >= m.next_id || !ids.insert(id) {
                return false;
            }
        }
        true
    }
    #[test]
    fn id_ranges_all_kind_orders_empty_adjacent_and_full_u64_bounds() {
        for [a, b, c] in [
            [1, 3, 5],
            [1, 5, 3],
            [3, 1, 5],
            [3, 5, 1],
            [5, 1, 3],
            [5, 3, 1],
        ] {
            assert!(disjoint(&[
                Some((a, a + 1)),
                Some((b, b + 1)),
                Some((c, c + 1))
            ]));
            assert!(valid(&mesh(&[a, a + 1], &[b, b + 1], &[c, c + 1], 7)));
        }
        for m in [
            mesh(&[], &[], &[], 1),
            mesh(&[1], &[], &[], 2),
            mesh(&[], &[1], &[], 2),
            mesh(&[], &[], &[1], 2),
            mesh(&[1], &[u64::MAX - 1], &[], u64::MAX),
        ] {
            assert_eq!(valid(&m), original(&m));
            assert!(valid(&m));
        }
        for m in [
            mesh(&[0], &[], &[], 1),
            mesh(&[], &[0], &[], 1),
            mesh(&[], &[], &[0], 1),
            mesh(&[2], &[], &[], 2),
            mesh(&[], &[2], &[], 2),
            mesh(&[], &[], &[2], 2),
            mesh(&[], &[], &[u64::MAX], u64::MAX),
        ] {
            assert_eq!(valid(&m), original(&m));
            assert!(!valid(&m));
        }
    }
    #[test]
    fn id_ranges_interleaved_sparse_and_duplicate_fallback() {
        assert!(!disjoint(&[Some((1, 8)), Some((2, 7)), Some((3, 6))]));
        assert!(valid(&mesh(&[1, 8], &[2, 7], &[3, 6], 9)));
        for m in [
            mesh(&[1, 8], &[1, 7], &[3, 6], 9),
            mesh(&[1, 8], &[2, 7], &[3, 7], 9),
            mesh(&[1, 8], &[2, 7], &[1, 6], 9),
            mesh(&[1, 3], &[3, 4], &[], 5),
        ] {
            assert_eq!(valid(&m), original(&m));
            assert!(!valid(&m));
        }
        let mut seed = 0x43e12867a9f0135du64;
        for _ in 0..2048 {
            let mut next = || {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                seed
            };
            let mut lists: [Vec<u64>; 3] = std::array::from_fn(|_| Vec::new());
            for list in &mut lists {
                for _ in 0..next() % 24 {
                    list.push(next() % 128);
                }
            }
            let m = mesh(&lists[0], &lists[1], &lists[2], next() % 130);
            assert_eq!(valid(&m), original(&m));
        }
    }
    #[test]
    fn id_ranges_preserve_topology_diagnostic_priority() {
        let mut m = mesh(&[1], &[1], &[], 0);
        m.vertices.insert(VertexId(1), [f32::NAN, 0., 0.]);
        m.game_attributes.colors.insert(FaceId(99), vec![[0.; 4]]);
        assert!(
            crate::validate_topology(&m)
                .unwrap_err()
                .to_string()
                .contains("corner colors")
        );
        m.game_attributes.colors.clear();
        assert!(
            crate::validate_topology(&m)
                .unwrap_err()
                .to_string()
                .contains("high-water mark must be nonzero")
        );
        m.next_id = 2;
        assert!(
            crate::validate_topology(&m)
                .unwrap_err()
                .to_string()
                .contains("nonfinite position")
        );
        m.vertices.insert(VertexId(1), [0.; 3]);
        assert!(
            crate::validate_topology(&m)
                .unwrap_err()
                .to_string()
                .contains("persistent ID uniqueness/high-water violation")
        );
    }
    #[test]
    fn id_ranges_entity_budget_still_precedes_nonfinite_and_id_errors() {
        let mut m = PolyMesh {
            vertices: (1..=100001).map(|id| (VertexId(id), [0.; 3])).collect(),
            ..PolyMesh::default()
        };
        m.vertices.insert(VertexId(1), [f32::NAN, 0., 0.]);
        assert!(
            crate::validate_topology(&m)
                .unwrap_err()
                .to_string()
                .contains("100000 entity budget")
        );
    }
    #[test]
    fn id_ranges_retained_meshes_match_original_id_predicates() {
        for path in [
            "artifacts/agent-workflow/baseline/reference/forearm_housing/grader-final.mesh.json",
            "artifacts/agent-workflow/baseline/reference/head/grader-final.mesh.json",
            "artifacts/agent-workflow/baseline/reference/scifi_doorway/grader-final.mesh.json",
            "artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2-mesh.json",
        ] {
            let bytes = std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(path),
            )
            .unwrap();
            let m: PolyMesh = serde_json::from_slice(&bytes).unwrap();
            assert!(original(&m), "{path}");
            assert_eq!(valid(&m), original(&m), "{path}");
        }
    }
}
