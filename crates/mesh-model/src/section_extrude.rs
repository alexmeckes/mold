//! A detached solid derived from an ordinary section's immutable world rings.
use super::*;
use num_rational::BigRational as R;
use num_traits::{Signed, Zero};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub plane: plane_trim::Plane<T>,
    pub start_offset: T,
    pub thickness: T,
    pub material: u32,
    pub coordinate_bound: T,
    pub max_rounding_error: T,
}
fn r(v: f64) -> R {
    R::from_float(v).expect("validated finite section extrusion coordinate")
}
fn bounded(v: R) -> Result<R, ModelError> {
    if v.numer().bits() > 4096 || v.denom().bits() > 4096 {
        Err(unsupported(
            "extrude_section exact arithmetic exceeds 4096-bit bound",
        ))
    } else {
        Ok(v)
    }
}
fn projection(p: [f64; 3], n: &[R; 3]) -> Result<R, ModelError> {
    bounded((0..3).map(|k| r(p[k]) * &n[k]).sum())
}
fn interval(points: &[[f64; 3]], normal: &[R; 3]) -> Result<(R, R), ModelError> {
    let mut low = None::<R>;
    let mut high = None::<R>;
    for &point in points {
        let q = projection(point, normal)?;
        low = Some(match low {
            Some(v) => v.min(q.clone()),
            None => q.clone(),
        });
        high = Some(match high {
            Some(v) => v.max(q),
            None => q,
        });
    }
    low.zip(high)
        .ok_or_else(|| invalid("extrude_section needs nonempty projection domains"))
}
fn scalar_interval(points: &[[f64; 3]], axis: usize) -> (f64, f64) {
    points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p[axis]), hi.max(p[axis]))
        })
}
fn detached(
    source: &[[f64; 3]],
    intended: &[[f64; 3]],
    actual: &[[f64; 3]],
    normal: &[R; 3],
) -> Result<(), ModelError> {
    for axis in 0..3 {
        let (s, t, a) = (
            scalar_interval(source, axis),
            scalar_interval(intended, axis),
            scalar_interval(actual, axis),
        );
        if (s.1 < t.0 && s.1 < a.0) || (t.1 < s.0 && a.1 < s.0) {
            return Ok(());
        }
    }
    let (s, t, a) = (
        interval(source, normal)?,
        interval(intended, normal)?,
        interval(actual, normal)?,
    );
    if (s.1 < t.0 && s.1 < a.0) || (t.1 < s.0 && a.1 < s.0) {
        Ok(())
    } else {
        Err(unsupported(
            "extrude_section requires a strict common axis or section-normal gap from all used source geometry, before and after rounding",
        ))
    }
}
fn area(points: &[[f64; 2]]) -> Result<R, ModelError> {
    bounded(
        (0..points.len())
            .map(|i| {
                r(points[i][0]) * r(points[(i + 1) % points.len()][1])
                    - r(points[i][1]) * r(points[(i + 1) % points.len()][0])
            })
            .sum(),
    )
}
fn normal(points: [[f64; 3]; 3]) -> Result<[R; 3], ModelError> {
    let [a, b, c] = points.map(|p| p.map(r));
    let u = std::array::from_fn::<_, 3, _>(|k| &b[k] - &a[k]);
    let v = std::array::from_fn::<_, 3, _>(|k| &c[k] - &a[k]);
    Ok([
        bounded(&u[1] * &v[2] - &u[2] * &v[1])?,
        bounded(&u[2] * &v[0] - &u[0] * &v[2])?,
        bounded(&u[0] * &v[1] - &u[1] * &v[0])?,
    ])
}
fn normal_audit(intended: [[f64; 3]; 3], actual: [[f64; 3]; 3]) -> Result<[R; 3], ModelError> {
    let a = normal(intended)?;
    let b = normal(actual)?;
    let d = bounded((0..3).map(|k| &a[k] * &b[k]).sum())?;
    let aa = bounded(a.iter().map(|x| x * x).sum())?;
    let bb = bounded(b.iter().map(|x| x * x).sum())?;
    if d <= R::zero()
        || bounded(&d * &d * R::from_integer(1_000_000_000_000u64.into()))? <= bounded(aa * bb)?
    {
        return Err(unsupported(
            "extrude_section rounding collapses, flips or ambiguously rotates a physical triangle",
        ));
    }
    Ok(b)
}
fn checked_uv(value: f64) -> Result<f32, ModelError> {
    let q = value as f32;
    if !value.is_finite()
        || !(0.0..=1.0).contains(&value)
        || !q.is_finite()
        || (value != 0. && q == 0.)
    {
        return Err(unsupported(
            "extrude_section generated UV coordinate is unresolved",
        ));
    }
    Ok(q)
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    let end = p.start_offset + p.thickness;
    if !p.start_offset.is_finite()
        || !p.thickness.is_finite()
        || p.thickness <= 0.
        || !end.is_finite()
        || end <= p.start_offset
        || !p.coordinate_bound.is_finite()
        || p.coordinate_bound <= 0.
        || !p.max_rounding_error.is_finite()
        || p.max_rounding_error < 0.
    {
        return Err(invalid(
            "extrude_section needs finite offset, positive resolved thickness/bound and nonnegative finite rounding error",
        ));
    }
    let report = plane_trim::inspect_section(source, faces, &p.plane)?;
    let [region] = report.regions.as_slice() else {
        return Err(unsupported(
            "extrude_section requires exactly one section region",
        ));
    };
    if region.holes.len() > 16 {
        return Err(unsupported(
            "extrude_section supports at most 16 section holes",
        ));
    }
    let loops = std::iter::once(&region.outer)
        .chain(&region.holes)
        .collect::<Vec<_>>();
    let mut world = Vec::new();
    let mut chart = Vec::new();
    let mut ranges = Vec::new();
    for (i, ring) in loops.iter().enumerate() {
        if !(3..=64).contains(&ring.len()) {
            return Err(unsupported(
                "extrude_section requires 3..64 corners per rim",
            ));
        }
        let range = world.len()..world.len() + ring.len();
        world.extend_from_slice(ring);
        let xy = if i == 0 {
            &region.profile.outer
        } else {
            &region.profile.holes[i - 1].points
        };
        if xy.len() != ring.len() {
            return Err(invalid("extrude_section world/profile ring mismatch"));
        }
        let a = area(xy)?;
        if (i == 0 && !a.is_positive()) || (i > 0 && !a.is_negative()) {
            return Err(unsupported("extrude_section section winding is unresolved"));
        }
        chart.extend_from_slice(xy);
        ranges.push(range);
    }
    let n = world.len();
    if n > 64 {
        return Err(unsupported(
            "extrude_section exceeds 64 total section corners",
        ));
    }
    let caps =
        precise::profile_triangulation::triangulate_connection_boundaries(&chart, &ranges, 1.)?;
    if caps.len() != n + 2 * region.holes.len() - 2 {
        return Err(invalid(
            "extrude_section cap does not preserve section holes",
        ));
    }
    let outer = &region.profile.outer;
    let low = std::array::from_fn::<_, 2, _>(|k| {
        outer.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)
    });
    let high = std::array::from_fn::<_, 2, _>(|k| {
        outer.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)
    });
    let uv_scale = (high[0] - low[0]).max(high[1] - low[1]);
    if !uv_scale.is_finite() || uv_scale <= 0. {
        return Err(unsupported("extrude_section cap UV scale is unresolved"));
    }
    let cap_uv = [true, false].map(|bottom| {
        chart
            .iter()
            .map(|p| {
                Ok([
                    checked_uv(if bottom {
                        (high[0] - p[0]) / uv_scale
                    } else {
                        (p[0] - low[0]) / uv_scale
                    })?,
                    checked_uv((p[1] - low[1]) / uv_scale)?,
                ])
            })
            .collect::<Result<Vec<_>, ModelError>>()
    });
    let [bottom_uv, top_uv] = cap_uv;
    let cap_uv = [bottom_uv?, top_uv?];
    let mut targets = Vec::with_capacity(2 * n);
    for offset in [p.start_offset, end] {
        for point in &world {
            let target = std::array::from_fn(|k| point[k] + report.frame.normal[k] * offset);
            if target.iter().any(|x| !x.is_finite()) {
                return Err(unsupported(
                    "extrude_section intended world coordinate is nonfinite",
                ));
            }
            targets.push(target);
        }
    }
    let mut represented = Vec::with_capacity(2 * n);
    for point in &targets {
        let mut q = [0.; 3];
        for k in 0..3 {
            q[k] = mesh_core::checked_f32(point[k], p.coordinate_bound, p.max_rounding_error)
                .map_err(|_| {
                    unsupported("extrude_section coordinate exceeds authored precision bounds")
                })?;
            if point[k] != 0. && q[k] == 0. {
                return Err(unsupported("extrude_section coordinate underflows f32"));
            }
            if bounded((r(f64::from(q[k])) - r(point[k])).abs())? > r(p.max_rounding_error) {
                return Err(unsupported(
                    "extrude_section exact L-infinity conversion exceeds authored rounding bound",
                ));
            }
        }
        represented.push(q);
    }
    let actual = represented
        .iter()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    let direction = report.frame.normal.map(r);
    for points in [&targets, &actual] {
        let lower = interval(&points[..n], &direction)?;
        let upper = interval(&points[n..], &direction)?;
        if lower.1 >= upper.0 {
            return Err(unsupported(
                "extrude_section bottom/top layers collapse or overlap along the section normal",
            ));
        }
    }
    let used = source
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let source_points = used
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    detached(&source_points, &targets, &actual, &direction)?;
    // Projection drops only the largest nonzero normal component. These are
    // existing world coordinate leaves, without f32 local-chart intermediates.
    let drop = (0..3)
        .max_by(|&a, &b| {
            report.frame.normal[a]
                .abs()
                .total_cmp(&report.frame.normal[b].abs())
        })
        .unwrap();
    let mut axes = [(drop + 1) % 3, (drop + 2) % 3];
    if report.frame.normal[drop] < 0. {
        axes.swap(0, 1);
    }
    for points in [&targets, &actual] {
        for layer in 0..2 {
            let xy = points[layer * n..(layer + 1) * n]
                .iter()
                .map(|p| [p[axes[0]], p[axes[1]]])
                .collect::<Vec<_>>();
            precise::profile_triangulation::check(&xy, &ranges)?;
        }
    }
    let face_count = 2 * caps.len() + n;
    let triangles = 2 * caps.len() + 2 * n;
    let new_edges = 3 * caps.len() + 2 * n;
    if source.vertices.len() + targets.len() > 32768
        || source.faces.len() + face_count > 16384
        || source.edges.len() + new_edges > 49152
    {
        return Err(unsupported("extrude_section exceeds merged entity budgets"));
    }
    let source_triangles = source
        .faces
        .values()
        .map(|f| f.vertices.len() + 2 * f.hole_starts.len() - 2)
        .sum::<usize>();
    if source_triangles + triangles > 32768 {
        return Err(unsupported(
            "extrude_section exceeds 32768 merged physical triangles",
        ));
    }
    source
        .next_id
        .checked_add((targets.len() + face_count + new_edges) as u64)
        .ok_or_else(|| invalid("extrude_section global ID capacity exhausted"))?;
    let mut mesh = PolyMesh {
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    let vertices = represented
        .into_iter()
        .map(|q| add_vertex(&mut mesh, q))
        .collect::<Result<Vec<_>, _>>()?;
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    for name in ["faces", "bottom", "top", "walls", "outer_walls"] {
        roles.insert(name.into(), vec![]);
    }
    for i in 0..region.holes.len() {
        roles.insert(format!("hole_{i}"), vec![]);
    }
    for (layer, name) in [(0, "bottom"), (1, "top")] {
        for &triangle in &caps {
            let mut t = triangle.map(|i| i + layer * n);
            if layer == 0 {
                t.swap(1, 2);
            }
            let id = add_face(
                &mut mesh,
                t.map(|i| vertices[i]).to_vec(),
                t.map(|i| cap_uv[layer][i - layer * n]).to_vec(),
                p.material,
            )?;
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut(name).unwrap().push(id);
        }
    }
    let mut seams = BTreeSet::new();
    for (i, range) in ranges.iter().enumerate() {
        let lengths = range
            .clone()
            .map(|a| {
                let b = if a + 1 == range.end {
                    range.start
                } else {
                    a + 1
                };
                let d = std::array::from_fn::<_, 3, _>(|k| world[b][k] - world[a][k]);
                d[0].hypot(d[1]).hypot(d[2])
            })
            .collect::<Vec<_>>();
        let perimeter = lengths.iter().sum::<f64>();
        if !perimeter.is_finite()
            || perimeter <= 0.
            || lengths.iter().any(|d| !d.is_finite() || *d <= 0.)
        {
            return Err(unsupported(
                "extrude_section wall UV perimeter is unresolved",
            ));
        }
        let mut cumulative = 0.;
        seams.insert(key([vertices[range.start], vertices[range.start + n]]));
        for a in range.clone() {
            let b = if a + 1 == range.end {
                range.start
            } else {
                a + 1
            };
            let u0 = checked_uv(cumulative / perimeter)?;
            cumulative += lengths[a - range.start];
            let u1 = if a + 1 == range.end {
                1.
            } else {
                checked_uv(cumulative / perimeter)?
            };
            if u1 <= u0 {
                return Err(unsupported(
                    "extrude_section wall UV edge collapses after conversion",
                ));
            }
            let id = add_face(
                &mut mesh,
                [a, b, b + n, a + n].map(|i| vertices[i]).to_vec(),
                vec![[u0, 0.], [u1, 0.], [u1, 1.], [u0, 1.]],
                p.material,
            )?;
            seams.insert(key([vertices[a], vertices[b]]));
            seams.insert(key([vertices[a + n], vertices[b + n]]));
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            for name in [
                "faces".into(),
                "walls".into(),
                if i == 0 {
                    "outer_walls".into()
                } else {
                    format!("hole_{}", i - 1)
                },
            ] {
                roles.get_mut(&name).unwrap().push(id);
            }
        }
    }
    let local = vertices
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    for (&id, f) in &mesh.faces {
        for triangle in face_triangles(&mesh, f)? {
            let t = triangle.map(|i| local[&f.vertices[i]]);
            let intended = t.map(|i| targets[i]);
            let published = t.map(|i| actual[i]);
            let norm = normal_audit(intended, published)?;
            let uv = triangle.map(|i| f.corner_uvs[i]);
            if mesh_core::orient2d_filtered(uv[0], uv[1], uv[2]).unwrap_or(0) != 1 {
                return Err(unsupported(
                    "extrude_section physical triangle UV area collapses or reverses",
                ));
            }
            if roles["bottom"].contains(&id) || roles["top"].contains(&id) {
                let positive = roles["top"].contains(&id);
                for norm in [normal(intended)?, norm] {
                    let d = bounded((0..3).map(|k| &norm[k] * &direction[k]).sum())?;
                    let projected = if report.frame.normal[drop] < 0. {
                        -norm[drop].clone()
                    } else {
                        norm[drop].clone()
                    };
                    if (positive && (d <= R::zero() || projected <= R::zero()))
                        || (!positive && (d >= R::zero() || projected >= R::zero()))
                    {
                        return Err(unsupported(
                            "extrude_section cap winding or projected bore is unresolved",
                        ));
                    }
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    for edge in mesh.edges.values_mut() {
        if seams.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    if mesh.edges.len() != new_edges {
        return Err(invalid(
            "extrude_section generated incidence differs from cap/rim topology",
        ));
    }
    // Audit intended binary64 geometry independently, so publication rounding
    // cannot hide an intended self-contact or unresolved physical wall fold.
    let mut ideal = precise::PreciseMeshV1::from(&mesh);
    for (i, id) in vertices.iter().enumerate() {
        ideal.vertices.insert(*id, targets[i]);
    }
    precise::validate(&ideal)?;
    solid_orientation::certify_precise(&ideal)?;
    merge_vertices::manifold(&mesh)?;
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut merged = source.clone();
    merged.vertices.extend(mesh.vertices);
    merged.faces.extend(mesh.faces);
    merged.edges.extend(mesh.edges);
    merged.next_id = mesh.next_id;
    roles.insert("section_sources".into(), region.source_faces.clone());
    roles.insert("untouched".into(), source.faces.keys().copied().collect());
    merge_vertices::manifold(&merged)?;
    validate(&merged)?;
    let mut plan = game::explicit_plan(source, merged, roles)?;
    plan.literal_positions = true;
    Ok(plan)
}
