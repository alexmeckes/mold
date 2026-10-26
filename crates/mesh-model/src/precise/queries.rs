//! Inclusive AABB selections over canonical binary64 logical coordinates.
use super::*;
use crate::queries::{BoundsMode, Query, QueryResult, SelectionKind};

pub fn query(mesh: &PreciseMeshV1, query: &Query) -> Result<QueryResult, ModelError> {
    validate(mesh)?;
    let (min, max, mode, kind) = match query {
        Query::VertexBounds { min, max } => {
            (min, max, BoundsMode::Contained, SelectionKind::Vertices)
        }
        Query::EdgeBounds { min, max, mode } => (min, max, *mode, SelectionKind::Edges),
        Query::FaceBounds { min, max, mode } => (min, max, *mode, SelectionKind::Faces),
        _ => {
            return Err(unsupported(
                "precise queries support only vertex_bounds, edge_bounds and face_bounds",
            ));
        }
    };
    if min.iter().chain(max).any(|x| !x.is_finite()) || (0..3).any(|i| min[i] > max[i]) {
        return Err(invalid(
            "precise spatial query requires finite ordered bounds",
        ));
    }
    let includes = |vertices: &[VertexId]| {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for v in vertices {
            for i in 0..3 {
                low[i] = low[i].min(mesh.vertices[v][i]);
                high[i] = high[i].max(mesh.vertices[v][i]);
            }
        }
        match mode {
            BoundsMode::Contained => (0..3).all(|i| low[i] >= min[i] && high[i] <= max[i]),
            BoundsMode::Intersects => (0..3).all(|i| high[i] >= min[i] && low[i] <= max[i]),
        }
    };
    let mut result = QueryResult {
        kind,
        faces: vec![],
        edges: vec![],
        vertices: vec![],
        boundary_loops: vec![],
    };
    match kind {
        SelectionKind::Vertices => {
            result.vertices = mesh
                .vertices
                .keys()
                .copied()
                .filter(|v| includes(&[*v]))
                .collect()
        }
        SelectionKind::Edges => {
            result.edges = mesh
                .edges
                .iter()
                .filter_map(|(&id, e)| includes(&e.vertices).then_some(id))
                .collect()
        }
        SelectionKind::Faces => {
            result.faces = mesh
                .faces
                .iter()
                .filter_map(|(&id, f)| includes(&f.vertices).then_some(id))
                .collect()
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PreciseMeshV1 {
        let legacy = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut mesh = PreciseMeshV1::from(&legacy);
        for p in mesh.vertices.values_mut() {
            p[0] = 1000. + p[0] * 1e-5;
        }
        mesh
    }
    #[test]
    fn binary64_bounds_distinguish_vertices_below_f32_spacing() {
        let mesh = fixture();
        let x = mesh
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min);
        assert!(mesh.vertices.values().all(|p| p[0] as f32 == 1000.));
        let result = query(
            &mesh,
            &Query::VertexBounds {
                min: [x, -1., 0.],
                max: [x, 1., 0.],
            },
        )
        .unwrap();
        assert_eq!(result.kind, SelectionKind::Vertices);
        assert_eq!(result.vertices.len(), 2);
        assert!(result.vertices.iter().all(|v| mesh.vertices[v][0] == x));
    }
    #[test]
    fn face_and_edge_modes_use_inclusive_aabb_semantics() {
        let mesh = fixture();
        let all_min = [999., -1., 0.];
        let all_max = [1001., 1., 0.];
        for mode in [BoundsMode::Contained, BoundsMode::Intersects] {
            assert_eq!(
                query(
                    &mesh,
                    &Query::FaceBounds {
                        min: all_min,
                        max: all_max,
                        mode
                    }
                )
                .unwrap()
                .faces
                .len(),
                1
            );
            assert_eq!(
                query(
                    &mesh,
                    &Query::EdgeBounds {
                        min: all_min,
                        max: all_max,
                        mode
                    }
                )
                .unwrap()
                .edges
                .len(),
                4
            );
        }
        let min = [1000., -0.5, 0.];
        let max = [1000., 0.5, 0.];
        assert_eq!(
            query(
                &mesh,
                &Query::FaceBounds {
                    min,
                    max,
                    mode: BoundsMode::Intersects
                }
            )
            .unwrap()
            .faces
            .len(),
            1
        );
        assert!(
            query(
                &mesh,
                &Query::FaceBounds {
                    min,
                    max,
                    mode: BoundsMode::Contained
                }
            )
            .unwrap()
            .faces
            .is_empty()
        );
        let min = [1000., -1., 0.];
        let max = min;
        assert_eq!(
            query(
                &mesh,
                &Query::EdgeBounds {
                    min,
                    max,
                    mode: BoundsMode::Intersects
                }
            )
            .unwrap()
            .edges
            .len(),
            1
        );
        assert!(
            query(
                &mesh,
                &Query::EdgeBounds {
                    min,
                    max,
                    mode: BoundsMode::Contained
                }
            )
            .unwrap()
            .edges
            .is_empty()
        );
    }
    #[test]
    fn invalid_bounds_and_unsupported_queries_reject() {
        let mesh = fixture();
        for (min, max) in [
            ([f64::NAN, 0., 0.], [1.; 3]),
            ([0.; 3], [f64::INFINITY; 3]),
            ([1.; 3], [0.; 3]),
        ] {
            assert!(query(&mesh, &Query::VertexBounds { min, max }).is_err());
            assert!(
                query(
                    &mesh,
                    &Query::FaceBounds {
                        min,
                        max,
                        mode: BoundsMode::Contained
                    }
                )
                .is_err()
            );
            assert!(
                query(
                    &mesh,
                    &Query::EdgeBounds {
                        min,
                        max,
                        mode: BoundsMode::Intersects
                    }
                )
                .is_err()
            );
        }
        assert!(query(&mesh, &Query::Material { material: 0 }).is_err());
    }
}
