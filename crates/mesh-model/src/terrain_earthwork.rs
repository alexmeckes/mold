//! Explicit piecewise-linear excavation/fill target with a pinned outer transition.
use super::*;
use crate::terrain_grade::TerrainGradeParams;
use num_traits::Zero;
use terrain_strip::{
    Rational, clip_rational, rational_area, rational_cross, rational_height, rational_polygon,
};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainEarthworkParams {
    pub footprint: Vec<[f64; 2]>,
    pub transition: Vec<[f64; 2]>,
    /// Positive CCW triangles partitioning the footprint with continuous absolute heights.
    pub target_triangles: Vec<[[f64; 3]; 3]>,
    pub max_displacement: f64,
}
pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainEarthworkParams,
) -> Result<OperationPlan, ModelError> {
    if p.target_triangles.is_empty()
        || p.target_triangles.len() > 128
        || p.target_triangles
            .iter()
            .flatten()
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err(invalid("earthwork requires 1..128 finite target triangles"));
    }
    terrain_footprint::polygon_triangles(&p.footprint, 16)?;
    let outer = rational_polygon(&p.footprint);
    let polygons = p
        .target_triangles
        .iter()
        .map(|t| rational_polygon(&t.map(|v| [v[0], v[1]])))
        .collect::<Vec<_>>();
    for (i, poly) in polygons.iter().enumerate() {
        let area = rational_area(poly);
        if area <= Rational::zero() || rational_area(&clip_rational(&outer, poly)) != area {
            return Err(unsupported(
                "earthwork targets must be positive triangles inside footprint",
            ));
        }
        for other in &polygons[..i] {
            if rational_area(&clip_rational(poly, other)) > Rational::zero() {
                return Err(unsupported("earthwork target triangles overlap"));
            }
        }
        // A vertex lying on another triangle must agree in height, including T junctions.
        for t in &p.target_triangles {
            for v in t {
                let xy = rational_polygon(&[[v[0], v[1]]])[0].clone();
                if (0..3)
                    .all(|k| rational_cross(&poly[k], &poly[(k + 1) % 3], &xy) >= Rational::zero())
                    && rational_height(&xy, p.target_triangles[i])
                        != Rational::from_float(v[2]).unwrap()
                {
                    return Err(unsupported(
                        "earthwork target heights disagree at shared boundary",
                    ));
                }
            }
        }
    }
    if polygons.iter().map(|t| rational_area(t)).sum::<Rational>() != rational_area(&outer) {
        return Err(unsupported(
            "earthwork targets do not exactly cover footprint",
        ));
    }
    if p.footprint.iter().any(|xy| {
        !p.target_triangles
            .iter()
            .flatten()
            .any(|v| [v[0], v[1]] == *xy)
    }) {
        return Err(unsupported(
            "earthwork footprint corners must be authored target vertices",
        ));
    }
    // The outer annulus has one segment per footprint edge: additional boundary
    // knots must lie on that same linear height edge, rather than introducing
    // an unrepresented discontinuity in the transition.
    for i in 0..p.footprint.len() {
        let j = (i + 1) % p.footprint.len();
        let a = &outer[i];
        let b = &outer[j];
        let endpoint = |xy: [f64; 2]| {
            p.target_triangles
                .iter()
                .flatten()
                .find(|v| [v[0], v[1]] == xy)
                .unwrap()[2]
        };
        let za = Rational::from_float(endpoint(p.footprint[i])).unwrap();
        let zb = Rational::from_float(endpoint(p.footprint[j])).unwrap();
        let axis = usize::from(a[0] == b[0]);
        for v in p.target_triangles.iter().flatten() {
            let xy = rational_polygon(&[[v[0], v[1]]])[0].clone();
            if rational_cross(a, b, &xy).is_zero() {
                let t = (&xy[axis] - &a[axis]) / (&b[axis] - &a[axis]);
                if t >= Rational::zero()
                    && t <= Rational::from_integer(1.into())
                    && Rational::from_float(v[2]).unwrap() != &za + &t * (&zb - &za)
                {
                    return Err(unsupported(
                        "earthwork boundary knots must match linear footprint edge heights",
                    ));
                }
            }
        }
    }
    terrain_grade::plan_with_targets(
        source,
        faces,
        &TerrainGradeParams {
            footprint: p.footprint.clone(),
            transition: p.transition.clone(),
            plane: [0.; 3],
            max_displacement: p.max_displacement,
        },
        Some(&p.target_triangles),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PolyMesh, Vec<FaceId>) {
        let out = game::plan(
            &PolyMesh::default(),
            &game::GameOperation::Create {
                surface: game::Surface::Heightfield {
                    size: [8., 8.],
                    divisions: [2, 2],
                    heights: vec![0.; 9],
                    diagonal: game::HeightfieldDiagonal::SouthwestNortheast,
                    base: Some(-2.),
                },
                origin: [0.; 3],
                material: 7,
            },
        )
        .unwrap();
        let mut mesh = out.topology;
        for &id in &out.output_roles["top"] {
            let uv = mesh.faces[&id]
                .vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0], p[1]]
                })
                .collect::<Vec<_>>();
            mesh.faces.get_mut(&id).unwrap().corner_uvs = uv.clone();
            mesh.game_attributes
                .uv1
                .insert(id, uv.iter().map(|p| [2. * p[0], 3. * p[1]]).collect());
            mesh.game_attributes.colors.insert(
                id,
                uv.iter()
                    .map(|p| [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.5, 1.])
                    .collect(),
            );
        }
        (mesh, out.output_roles["top"].clone())
    }
    fn params() -> TerrainEarthworkParams {
        let footprint = vec![[-2., -0.5], [2., -0.5], [2., 0.5], [-2., 0.5]];
        let v = footprint
            .iter()
            .map(|p| [p[0], p[1], -0.5 + 0.125 * p[0]])
            .collect::<Vec<_>>();
        TerrainEarthworkParams {
            footprint,
            transition: vec![[-3., -1.5], [3., -1.5], [3., 1.5], [-3., 1.5]],
            target_triangles: vec![[v[0], v[1], v[2]], [v[0], v[2], v[3]]],
            max_displacement: 1.,
        }
    }
    #[test]
    fn recessed_sloping_channel_preserves_outside_material_and_closed_topology() {
        let (source, faces) = fixture();
        let out = plan(&source, &faces, &params()).unwrap();
        for id in &out.output_roles["pad"] {
            let f = &out.topology.faces[id];
            assert_eq!(f.material, 7);
            for id in &f.vertices {
                let p = out.topology.vertices[id];
                assert!((p[2] - (-0.5 + 0.125 * p[0])).abs() < 1e-6);
            }
        }
        for id in &out.output_roles["faces"] {
            let f = &out.topology.faces[id];
            for (i, v) in f.vertices.iter().enumerate() {
                let q = out.topology.vertices[v];
                assert!((f.corner_uvs[i][0] - q[0]).abs() < 1e-6);
                assert!((out.topology.game_attributes.uv1[id][i][1] - 3. * q[1]).abs() < 1e-6);
                assert!(
                    (out.topology.game_attributes.colors[id][i][0] - (q[0] + 4.) / 8.).abs() < 1e-6
                );
            }
        }
        for (id, p) in &source.vertices {
            if p[0].abs() >= 3. || p[1].abs() >= 1.5 || p[2] < 0. {
                assert_eq!(out.topology.vertices[id], *p);
            }
        }
        let mut counts = BTreeMap::new();
        for f in out.topology.faces.values() {
            for (a, b) in f.boundary_corner_pairs().unwrap() {
                *counts
                    .entry(key([f.vertices[a], f.vertices[b]]))
                    .or_insert(0) += 1;
            }
        }
        assert!(counts.values().all(|n| *n == 2));
    }
    #[test]
    fn invalid_target_partitions_and_strict_displacement_reject_atomically() {
        let (source, faces) = fixture();
        let original = source.clone();
        let mut p = params();
        p.target_triangles.pop();
        assert!(plan(&source, &faces, &p).is_err());
        let mut p = params();
        p.target_triangles.push(p.target_triangles[0]);
        assert!(plan(&source, &faces, &p).is_err());
        let mut p = params();
        p.target_triangles[1][0][2] += 0.1;
        assert!(plan(&source, &faces, &p).is_err());
        let mut p = params();
        for t in &mut p.target_triangles {
            for v in t {
                v[2] = 0.1;
            }
        }
        p.max_displacement = 0.1;
        assert!(plan(&source, &faces, &p).is_err());
        assert_eq!(source, original);
    }
}
