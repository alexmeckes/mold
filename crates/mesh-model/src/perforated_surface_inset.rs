//! Source-traced local tangent insets of a checked perforated patch.
use super::*;
pub use perforated_region_extrude::NamedHole;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Explicit source-facing direction for the checked projected graph domain.
    /// Width remains intrinsic local tangent travel, not projected chart width.
    pub direction: [f32; 3],
    pub rings: Vec<inset_surface_region::Ring>,
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    holes: &[NamedHole],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    inset_surface_region::build_perforated(source, faces, holes, params)
}

// The unchanged root boundaries and topology define the same projected domain.
// Positive exact orientation of every intended physical triangle prevents f32
// rounding from hiding a fold in that domain.
pub(crate) fn audit_projection(
    mesh: &PolyMesh,
    targets: &BTreeMap<VertexId, [f64; 3]>,
    faces: &[FaceId],
    direction: [f32; 3],
) -> Result<(), ModelError> {
    use num_rational::BigRational as R;
    let drop = (0..3)
        .max_by(|&a, &b| direction[a].abs().total_cmp(&direction[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let positive = direction[drop] > 0.;
    let zero = R::from_integer(0.into());
    let exact = |x: f64| {
        R::from_float(x).ok_or_else(|| {
            invalid("perforated inset intended projection requires finite positions")
        })
    };
    for id in faces {
        let face = &mesh.faces[id];
        for tri in face_triangles(mesh, face)? {
            let q = tri.map(|i| {
                let v = face.vertices[i];
                targets
                    .get(&v)
                    .copied()
                    .unwrap_or(mesh.vertices[&v].map(f64::from))
            });
            let a = [exact(q[0][axes[0]])?, exact(q[0][axes[1]])?];
            let b = [exact(q[1][axes[0]])?, exact(q[1][axes[1]])?];
            let c = [exact(q[2][axes[0]])?, exact(q[2][axes[1]])?];
            let det = (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]);
            if det == zero || (det > zero) != positive {
                return Err(unsupported(
                    "perforated inset intended triangle folds or collapses in the source projection",
                ));
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intended_projection_is_checked_without_f32_narrowing() {
        let params = indexed_surface::Params {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            faces: vec![vec![0, 1, 2]],
            face_groups: BTreeMap::new(),
            vertex_groups: BTreeMap::new(),
            coordinate_bound: 2.,
            max_rounding_error: 0.,
            material: 0,
        };
        let p = plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap();
        let mesh = &p.topology;
        let id = *mesh.faces.keys().next().unwrap();
        audit_projection(mesh, &BTreeMap::new(), &[id], [0., 0., 1.]).unwrap();
        let vertex = mesh.faces[&id].vertices[2];
        let targets = BTreeMap::from([(vertex, [0., -f64::MIN_POSITIVE, 0.])]);
        assert!(audit_projection(mesh, &targets, &[id], [0., 0., 1.]).is_err());
    }
}
