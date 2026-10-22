//! Atomic open-sheet fitting, target-normal thickness, and certified separation.
//!
//! Projection samples the represented target at source vertices. Both skins use
//! those same normals; this is not an offset of a continuous mathematical surface.
//! Every represented panel triangle (including rims) is checked against every
//! selected target triangle. Separation certificates use outward-rounded f64
//! interval arithmetic, independently of the approximate closest-feature search.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub projection: conform::Projection,
    pub max_distance: f32,
    /// Near-skin offset at sampled vertices along the explicit target normal.
    pub clearance: f32,
    /// Required distance for ALL represented panel/selected-target triangle pairs.
    pub minimum_separation: f32,
    pub thickness: f32,
    pub normal_policy: conform::NormalPolicy,
    pub ambiguity: conform::AmbiguityPolicy,
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Contact {
    pub vertex: VertexId,
    pub source: [f32; 3],
    pub hit: conform::ProjectionSample,
    pub near: [f32; 3],
    pub far: [f32; 3],
    pub achieved_near_offset: f64,
    pub achieved_far_offset: f64,
    pub achieved_thickness: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub contacts: Vec<Contact>,
    pub bounds: [[f32; 3]; 2],
    /// Lower bound on the minimum distance of all represented triangle pairs.
    pub minimum_separation_lower_bound: f64,
    /// Upper bound from represented vertex pairs; deliberately not a tight distance.
    pub minimum_separation_upper_bound: f64,
    pub checked_triangle_pairs: usize,
    pub panel_triangles: usize,
    pub target_triangles: usize,
}
pub struct Output {
    pub mesh: PolyMesh,
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
    pub report: Report,
}
/// Read-only: computes the same fully validated candidate as the atomic edit.
/// Errors include the missed source vertex, normal ambiguity, intersection
/// witnesses, or failing panel/target face and triangle separation certificate.
pub fn inspect(
    source: &PolyMesh,
    faces: &[FaceId],
    target_faces: &[FaceId],
    params: &Params,
) -> Result<Report, ModelError> {
    Ok(build(source, faces, target_faces, params)?.report)
}
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    target_faces: &[FaceId],
    p: &Params,
) -> Result<Output, ModelError> {
    validate(source)?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let targets = target_faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || faces.len() > 512
        || faces.iter().any(|f| !source.faces.contains_key(f))
        || targets.is_empty()
        || targets.len() != target_faces.len()
        || target_faces.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid(
            "fitted_panel requires 1..512 unique sheet faces and unique live target faces",
        ));
    }
    if [p.clearance, p.minimum_separation, p.thickness]
        .iter()
        .any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
        || p.minimum_separation > p.clearance
        || !p.max_distance.is_finite()
        || p.max_distance <= 0.
        || p.max_distance > 1e6
    {
        return Err(invalid(
            "fitted_panel requires positive finite distance/clearance/separation/thickness <=1e6 and minimum_separation <= clearance",
        ));
    }
    if let conform::Projection::Directional { direction } = p.projection {
        let d = direction.map(f64::from);
        if !dot(d, d).is_finite() || dot(d, d) <= 0. {
            return Err(invalid(
                "fitted_panel directional projection requires finite nonzero direction",
            ));
        }
    }
    if faces.iter().any(|f| {
        let face = &source.faces[f];
        !face.hole_starts.is_empty() || !(3..=4).contains(&face.vertices.len())
    }) {
        return Err(unsupported(
            "fitted_panel sheet requires triangles or quads without face holes",
        ));
    }
    let vertices = faces
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if vertices.len() > 1024
        || target_faces.iter().any(|f| {
            source.faces[f]
                .vertices
                .iter()
                .any(|v| vertices.contains(v))
        })
    {
        return Err(unsupported(
            "fitted_panel requires <=1024 sheet vertices disjoint from target vertices",
        ));
    }
    if source.faces.iter().any(|(f, face)| {
        !selected.contains(f) && face.vertices.iter().any(|v| vertices.contains(v))
    }) {
        return Err(unsupported(
            "fitted_panel requires complete selected sheet components",
        ));
    }
    let target = game::extract(source, target_faces, game::RegionCap::Open)?;
    let ids = vertices.iter().copied().collect::<Vec<_>>();
    let samples = conform::inspect_projection(
        &target,
        &ids.iter().map(|v| source.vertices[v]).collect::<Vec<_>>(),
        &p.projection,
        p.max_distance,
        p.normal_policy,
        p.ambiguity,
    )?;
    let mut conformed = source.clone();
    let mut normals = BTreeMap::new();
    let mut hits = BTreeMap::new();
    for (&v, sample) in ids.iter().zip(samples.samples) {
        let hit = sample.ok_or_else(|| {
            unsupported(format!(
                "fitted_panel projection missed vertex{} within max_distance",
                v.0
            ))
        })?;
        let far = std::array::from_fn::<_, 3, _>(|k| {
            hit.point[k] + hit.normal[k] * (f64::from(p.clearance) + f64::from(p.thickness))
        });
        let position = far.map(|x| x as f32);
        let tolerance =
            f64::from(p.max_distance).max(f64::from(p.clearance) + f64::from(p.thickness)) * 2e-6;
        if position
            .iter()
            .zip(far)
            .any(|(&a, b)| !a.is_finite() || (f64::from(a) - b).abs() > tolerance)
        {
            return Err(unsupported(format!(
                "fitted_panel vertex{} exceeds projection-relative f32 error bound2e-6",
                v.0
            )));
        }
        normals.insert(v, hit.normal);
        hits.insert(v, hit);
        conformed.vertices.insert(v, position);
    }
    crate::lattice::declare_quads(&mut conformed, &vertices);
    validate(&conformed)?;
    // Require the retained skin to face away from the target. This also rejects
    // projection folds or an oppositely wound sheet before thickening it.
    for &f in &selected {
        let face = &conformed.faces[&f];
        for tri in face_triangles(&conformed, face)? {
            let vs = tri.map(|i| face.vertices[i]);
            let xyz = vs.map(|v| conformed.vertices[&v].map(f64::from));
            let n = cross(sub(xyz[1], xyz[0]), sub(xyz[2], xyz[0]));
            if vs
                .iter()
                .any(|v| dot(n, normals[v]) <= dot(n, n).sqrt() * 1e-6)
            {
                return Err(unsupported(format!(
                    "fitted_panel projected face{} folds, grazes, or opposes target normal",
                    f.0
                )));
            }
        }
    }
    let faces = selected.iter().copied().collect::<Vec<_>>();
    let shell = shell_finish::finish_with_normals(
        &conformed,
        &faces,
        &shell_finish::ShellParams {
            thickness: p.thickness,
            material: p.material,
            rim: shell_finish::RimProfile::Straight,
        },
        &normals,
    )?;
    // Check the entire document, including all skins/rims, unselected target
    // walls, and other components. No adjacent pair is skipped wholesale.
    spatial::reject_intersections(&shell.mesh)?;
    let panel = game::extract(&shell.mesh, &shell.roles["faces"], game::RegionCap::Open)?;
    let (lower, upper, pairs, panel_triangles, target_triangles) =
        separation(&panel, &target, p.minimum_separation)?;
    let mut backmap = BTreeMap::new();
    for (&front, &back) in faces.iter().zip(&shell.roles["back"]) {
        for (&a, &b) in conformed.faces[&front]
            .vertices
            .iter()
            .zip(shell.mesh.faces[&back].vertices.iter().rev())
        {
            backmap.insert(a, b);
        }
    }
    let contacts = ids
        .iter()
        .map(|v| {
            let hit = hits[v].clone();
            let near = shell.mesh.vertices[&backmap[v]];
            let far = shell.mesh.vertices[v];
            // A generous projection range must never relax the requested local
            // clearance or thickness. Audit reconstructed VECTOR offsets, not
            // just their component along the normal. Unresolvable f64 audits
            // reject as well; the roundoff budget consumes the tolerance.
            let tolerance = f64::from(p.clearance.min(p.thickness)) * 1e-5;
            let scale = near.iter().chain(&far).map(|x| f64::from(*x).abs())
                .chain(hit.point.iter().map(|x| x.abs())).fold(0., f64::max);
            let arithmetic_error = scale * f64::EPSILON * 32.;
            for k in 0..3 {
                let near_error = (f64::from(near[k]) - hit.point[k] - hit.normal[k] * f64::from(p.clearance)).abs();
                let far_error = (f64::from(far[k]) - hit.point[k] - hit.normal[k] * (f64::from(p.clearance) + f64::from(p.thickness))).abs();
                let thickness_error = (f64::from(far[k]) - f64::from(near[k]) - hit.normal[k] * f64::from(p.thickness)).abs();
                if near_error.max(far_error).max(thickness_error) + arithmetic_error > tolerance {
                    return Err(unsupported(format!("fitted_panel vertex{} local offset audit failed at axis{k}: near_error{near_error}, far_error{far_error}, thickness_error{thickness_error}, arithmetic_error{arithmetic_error}, tolerance{tolerance}", v.0)));
                }
            }
            Ok(Contact {
                vertex: *v,
                source: source.vertices[v],
                achieved_near_offset: dot(sub(near.map(f64::from), hit.point), hit.normal),
                achieved_far_offset: dot(sub(far.map(f64::from), hit.point), hit.normal),
                achieved_thickness: dot(sub(far.map(f64::from), near.map(f64::from)), hit.normal),
                hit,
                near,
                far,
            })
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let bounds = [
        std::array::from_fn(|k| {
            panel
                .vertices
                .values()
                .map(|v| v[k])
                .fold(f32::INFINITY, f32::min)
        }),
        std::array::from_fn(|k| {
            panel
                .vertices
                .values()
                .map(|v| v[k])
                .fold(f32::NEG_INFINITY, f32::max)
        }),
    ];
    Ok(Output {
        mesh: shell.mesh,
        roles: shell.roles,
        provenance: shell.provenance,
        report: Report {
            contacts,
            bounds,
            minimum_separation_lower_bound: lower,
            minimum_separation_upper_bound: upper,
            checked_triangle_pairs: pairs,
            panel_triangles,
            target_triangles,
        },
    })
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
// IEEE round-to-nearest operations, widened one representable f64 each way.
// All source coordinates are f32, exactly representable in f64. Candidate axes
// may be approximate: ANY finite axis gives a sound projection lower bound.
fn up(x: f64) -> f64 {
    x.next_up()
}
fn down(x: f64) -> f64 {
    x.next_down()
}
fn dot_interval(a: [f64; 3], b: [f64; 3]) -> [f64; 2] {
    let mut r = [0.; 2];
    for k in 0..3 {
        let x = a[k] * b[k];
        r = [down(r[0] + down(x)), up(r[1] + up(x))];
    }
    r
}
fn axis_bound(a: [[f64; 3]; 3], b: [[f64; 3]; 3], axis: [f64; 3]) -> f64 {
    let length = up(dot_interval(axis, axis)[1].max(0.).sqrt());
    if !length.is_finite() || length <= 0. {
        return 0.;
    }
    let pa = a.map(|p| dot_interval(p, axis));
    let pb = b.map(|p| dot_interval(p, axis));
    let amin = pa.iter().map(|v| v[0]).fold(f64::INFINITY, f64::min);
    let amax = pa.iter().map(|v| v[1]).fold(f64::NEG_INFINITY, f64::max);
    let bmin = pb.iter().map(|v| v[0]).fold(f64::INFINITY, f64::min);
    let bmax = pb.iter().map(|v| v[1]).fold(f64::NEG_INFINITY, f64::max);
    down(down((bmin - amax).max(amin - bmax)).max(0.) / length).max(0.)
}
fn point_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    let e = sub(b, a);
    let t = (dot(sub(p, a), e) / dot(e, e)).clamp(0., 1.);
    std::array::from_fn(|k| a[k] + e[k] * t)
}
fn point_triangle(p: [f64; 3], t: [[f64; 3]; 3]) -> [f64; 3] {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let d = dot(sub(p, t[0]), n) / dot(n, n);
    let q = std::array::from_fn(|k| p[k] - d * n[k]);
    if (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(q, t[k])), n) >= 0.) {
        return q;
    }
    (0..3)
        .map(|k| point_segment(p, t[k], t[(k + 1) % 3]))
        .min_by(|a, b| dot(sub(*a, p), sub(*a, p)).total_cmp(&dot(sub(*b, p), sub(*b, p))))
        .unwrap()
}
fn pair_bound(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> f64 {
    let mut axes = vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let ae = std::array::from_fn::<_, 3, _>(|i| sub(a[(i + 1) % 3], a[i]));
    let be = std::array::from_fn::<_, 3, _>(|i| sub(b[(i + 1) % 3], b[i]));
    axes.push(cross(ae[0], ae[1]));
    axes.push(cross(be[0], be[1]));
    for e in ae {
        for f in be {
            axes.push(cross(e, f));
        }
    }
    for p in a {
        axes.push(sub(p, point_triangle(p, b)));
    }
    for p in b {
        axes.push(sub(p, point_triangle(p, a)));
    }
    // Edge/edge closest vectors cover disjoint nearly parallel edge features.
    for i in 0..3 {
        for j in 0..3 {
            let u = ae[i];
            let v = be[j];
            let w = sub(a[i], b[j]);
            let aa = dot(u, u);
            let bb = dot(u, v);
            let cc = dot(v, v);
            let dd = dot(u, w);
            let ee = dot(v, w);
            let det = aa * cc - bb * bb;
            if det > 0. {
                let s = (bb * ee - cc * dd) / det;
                let t = (aa * ee - bb * dd) / det;
                if (0. ..=1.).contains(&s) && (0. ..=1.).contains(&t) {
                    axes.push(std::array::from_fn(|k| w[k] + u[k] * s - v[k] * t));
                }
            }
        }
    }
    axes.into_iter()
        .filter(|a| a.iter().all(|x| x.is_finite()))
        .map(|axis| axis_bound(a, b, axis))
        .fold(0., f64::max)
}
fn separation(
    panel: &PolyMesh,
    target: &PolyMesh,
    minimum: f32,
) -> Result<(f64, f64, usize, usize, usize), ModelError> {
    let a = triangulate(panel)?;
    let b = triangulate(target)?;
    let pairs = a
        .mesh
        .triangles
        .len()
        .checked_mul(b.mesh.triangles.len())
        .ok_or_else(|| unsupported("fitted_panel triangle pair overflow"))?;
    if pairs > 2_000_000 {
        return Err(unsupported(
            "fitted_panel separation exceeds 2000000 triangle pairs",
        ));
    }
    let mut lower = f64::INFINITY;
    let mut upper = f64::INFINITY;
    for (i, ta) in a.mesh.triangles.iter().enumerate() {
        let aa = ta.map(|v| a.mesh.positions[v as usize].map(f64::from));
        for (j, tb) in b.mesh.triangles.iter().enumerate() {
            let bb = tb.map(|v| b.mesh.positions[v as usize].map(f64::from));
            let bound = pair_bound(aa, bb);
            if bound < f64::from(minimum) {
                return Err(unsupported(format!(
                    "fitted_panel minimum_separation certificate failed: panel face{} triangle{i}, target face{} triangle{j}, lower_bound{bound}, required{minimum}",
                    a.triangle_faces[i].0, b.triangle_faces[j].0
                )));
            }
            lower = lower.min(bound);
            for x in aa {
                for y in bb {
                    // f32 differences are exact in f64 except exponent gaps; widen
                    // each subtraction before squared-length upper evaluation.
                    let delta = std::array::from_fn::<_, 3, _>(|k| up((x[k] - y[k]).abs()));
                    upper = upper.min(up(dot_interval(delta, delta)[1].max(0.).sqrt()));
                }
            }
        }
    }
    Ok((
        lower,
        upper,
        pairs,
        a.mesh.triangles.len(),
        b.mesh.triangles.len(),
    ))
}

#[cfg(test)]
mod interval_tests {
    use super::*;
    #[test]
    fn projected_interval_certificates_never_exceed_rotated_analytic_gap() {
        // Parallel congruent triangles, translated exactly along their normal.
        // Plane z=x+y, normal (-1,-1,1), represented integer coordinates.
        for origin in [0., 1_048_576., -1_048_576.] {
            let a = [[0., 0., 0.], [4., 0., 4.], [0., 4., 4.]].map(|p| p.map(|x| x + origin));
            let b = a.map(|p| [p[0] - 1., p[1] - 1., p[2] + 1.]);
            let exact = 3f64.sqrt();
            let lower = pair_bound(a, b);
            assert!(lower <= exact, "{lower} > {exact}");
            assert!(lower > exact - 1e-7, "{lower} too loose");
            for axis in [
                [1., 2., 3.],
                [-1., -1., 1.],
                [1e-35, 2e-35, 3e-35],
                [1e35, 2e35, 3e35],
                [0.; 3],
            ] {
                assert!(axis_bound(a, b, axis) <= exact);
            }
        }
    }
    #[test]
    fn skew_vertex_face_and_edge_edge_distance_bounds() {
        let a = [[0., 0., 0.], [4., 0., 0.], [0., 4., 0.]];
        let b = [[1., 1., 2.], [2., 1., 3.], [1., 2., 3.]];
        // Nearest feature is b[0] to the interior of a, analytically distance 2.
        let lower = pair_bound(a, b);
        assert!(lower <= 2. && lower > 2. - 1e-12);
        let a = [[-2., 0., 0.], [2., 0., 0.], [0., -1., -1.]];
        let b = [[0., -2., 2.], [0., 2., 2.], [1., 0., 3.]];
        // Nearest points lie inside the two skew boundary edges.
        let lower = pair_bound(a, b);
        assert!(lower <= 2. && lower > 2. - 1e-12);
        // Intersecting/coplanar triangles cannot acquire a positive certificate.
        assert_eq!(pair_bound(a, a), 0.);
    }
}
