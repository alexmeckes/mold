//! Sampled rounds on bounded rectangular details and miter-joined planar rims.
//!
//! Detail corner sections use concentric circular arcs. Rim straight-edge normal
//! sections are circular; sharp polygon corners use shared miter junctions rather
//! than a spherical or general rolling-ball construction.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub points: Vec<[f64; 3]>,
    pub corner_radius: f64,
    pub corner_segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Params {
    Pocket {
        depth: f64,
        rim_radius: f64,
        base_radius: f64,
        segments: u32,
    },
    Through {
        rim_radius: f64,
        segments: u32,
    },
    Pad {
        height: f64,
        rim_radius: f64,
        base_radius: f64,
        segments: u32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RimFilletParams {
    pub radius: f64,
    pub segments: u32,
    pub boundary: RimBoundary,
}

fn segments(n: u32) -> Result<(), ModelError> {
    if !(2..=16).contains(&n) {
        return Err(invalid("rounded detail segment counts must be 2..16"));
    }
    Ok(())
}
fn trig(i: u32, n: u32) -> (f64, f64) {
    // Exact endpoint values are essential for shared tangencies and slot dedup.
    if i == 0 {
        (0., 1.)
    } else if i == n {
        (1., 0.)
    } else {
        (f64::from(i) * std::f64::consts::FRAC_PI_2 / f64::from(n)).sin_cos()
    }
}
struct RoundedRectangle {
    centers: Vec<P>,
    normals: Vec<P>,
    radius: f64,
}
impl RoundedRectangle {
    fn new(region: &Region, profile: &Profile) -> Result<Self, ModelError> {
        segments(profile.corner_segments)?;
        if profile.points.len() != 4 || profile.points.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid(
                "rounded detail requires four finite authored rectangular corners",
            ));
        }
        let mut world = profile.points.clone();
        let projected = world.iter().map(|v| region.project(*v)).collect::<Vec<_>>();
        if crate::profile_solid::area(&projected) < 0. {
            world.reverse();
        }
        // Measure authored world-space edges rather than projected differences:
        // slot equality must not depend on a cap triangulation's arbitrary frame.
        let edge = sub(world[1], world[0]);
        let w = norm(edge);
        let h = norm(sub(world[3], world[0]));
        let ex = edge.map(|v| v / w);
        let ey = cross(region.normal, ex);
        let expected = [[0., 0.], [w, 0.], [w, h], [0., h]];
        for (actual, q) in world.iter().zip(expected) {
            let target = std::array::from_fn(|k| world[0][k] + ex[k] * q[0] + ey[k] * q[1]);
            if norm(sub(*actual, target)) > region.scale * 1e-10 {
                return Err(unsupported(
                    "rounded detail footprint must be a right-angle rectangle",
                ));
            }
        }
        let p0 = region.project(world[0]);
        let u = [dot(ex, region.x), dot(ex, region.y)];
        let v = [dot(ey, region.x), dot(ey, region.y)];
        let r = profile.corner_radius;
        if !w.is_finite()
            || !h.is_finite()
            || w <= 0.
            || h <= 0.
            || !r.is_finite()
            || r <= 0.
            || r > 1e6
            || r > w.min(h) / 2.
        {
            return Err(invalid(
                "rounded rectangle radius must be positive <=1e6 and at most half its shorter edge",
            ));
        }
        let centers = [[r, r], [w - r, r], [w - r, h - r], [r, h - r]];
        let normals = [
            [[-1., 0.], [0., -1.]],
            [[0., -1.], [1., 0.]],
            [[1., 0.], [0., 1.]],
            [[0., 1.], [-1., 0.]],
        ];
        let mut cs = vec![];
        let mut ns = vec![];
        for corner in 0..4 {
            for i in 0..=profile.corner_segments {
                let (s, c) = trig(i, profile.corner_segments);
                let n = [
                    normals[corner][0][0] * c + normals[corner][1][0] * s,
                    normals[corner][0][1] * c + normals[corner][1][1] * s,
                ];
                let center = centers[corner];
                if cs.last() == Some(&center) && ns.last() == Some(&n) {
                    continue;
                }
                cs.push(center);
                ns.push(n);
            }
        }
        if cs.first() == cs.last() && ns.first() == ns.last() {
            cs.pop();
            ns.pop();
        }
        let cs = cs
            .into_iter()
            .map(|q| {
                [
                    p0[0] + u[0] * q[0] + v[0] * q[1],
                    p0[1] + u[1] * q[0] + v[1] * q[1],
                ]
            })
            .collect();
        let ns = ns
            .into_iter()
            .map(|q| [u[0] * q[0] + v[0] * q[1], u[1] * q[0] + v[1] * q[1]])
            .collect();
        Ok(Self {
            centers: cs,
            normals: ns,
            radius: r,
        })
    }
    fn row(&self, d: f64) -> Result<Vec<P>, ModelError> {
        if self.radius + d <= 0. {
            return Err(unsupported(
                "rounded detail inward fillet collapses its corner radius",
            ));
        }
        Ok(self
            .centers
            .iter()
            .zip(&self.normals)
            .map(|(c, n)| {
                [
                    c[0] + (self.radius + d) * n[0],
                    c[1] + (self.radius + d) * n[1],
                ]
            })
            .collect())
    }
    fn corner_edges(&self) -> Vec<bool> {
        (0..self.normals.len())
            .map(|i| self.normals[i] != self.normals[(i + 1) % self.normals.len()])
            .collect()
    }
}
fn blend_join(
    b: &mut Builder<'_>,
    a: &[VertexId],
    c: &[VertexId],
    role: &str,
    corners: &[bool],
) -> Result<(), ModelError> {
    let before = b.roles["faces"].len();
    b.join(a, c, role)?;
    let ids = b.roles["faces"][before..].to_vec();
    b.roles.get_mut("fillet").unwrap().extend(&ids);
    for (id, corner) in ids.into_iter().zip(corners) {
        if *corner {
            b.roles.get_mut("corner_patch").unwrap().push(id);
        }
    }
    Ok(())
}
fn finish(
    mut b: Builder<'_>,
    vertices: BTreeMap<String, Vec<VertexId>>,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let attributes = b
        .source
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect();
    subdivision::rebuild_edges(&mut b.mesh, &attributes)?;
    for (id, e) in &mut b.mesh.edges {
        if !b.source.edges.contains_key(id) {
            e.seam = true;
        }
    }
    let scale = dimensional::feature(&b.mesh, &b.mesh.faces.keys().copied().collect::<Vec<_>>())?;
    for r in &mut b.positions {
        r.max_error = r.max_error.min(scale * 2e-6);
        if r.anchor
            .iter()
            .chain(&r.target)
            .any(|v| v.abs() > scale * 1e8)
        {
            return Err(unsupported(
                "rounded detail coordinates exceed feature-relative 1e8 range",
            ));
        }
    }
    let edges = vertices
        .iter()
        .map(|(name, row)| {
            let keys = (0..row.len())
                .map(|i| key([row[i], row[(i + 1) % row.len()]]))
                .collect::<BTreeSet<_>>();
            (
                name.clone(),
                b.mesh
                    .edges
                    .iter()
                    .filter_map(|(id, e)| keys.contains(&key(e.vertices)).then_some(*id))
                    .collect(),
            )
        })
        .collect();
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![PreciseGeometryCheckV1::SolidOrientation],
        audit: None,
        source: b.source.clone(),
        topology: b.mesh,
        positions: b.positions,
        output_roles: b.roles,
        vertex_roles: vertices,
        edge_roles: edges,
        provenance: b.provenance,
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

/// Rounded rectangles/capsules with circular rim and concave attachment/floor
/// sections, sharing indexed corner strips. Straight walls remain between blends.
pub fn plan(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    exit_faces: &[FaceId],
    profile: &Profile,
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let (extent, rim, base, n, pad, through) = match *params {
        Params::Pocket {
            depth,
            rim_radius,
            base_radius,
            segments,
        } => (depth, rim_radius, base_radius, segments, false, false),
        Params::Pad {
            height,
            rim_radius,
            base_radius,
            segments,
        } => (height, rim_radius, base_radius, segments, true, false),
        Params::Through {
            rim_radius,
            segments,
        } => (0., rim_radius, 0., segments, false, true),
    };
    segments(n)?;
    if !rim.is_finite() || !base.is_finite() || rim < 0. || base < 0. || rim > 1e6 || base > 1e6 {
        return Err(invalid(
            "rounded fillet radii must be finite and nonnegative <=1e6",
        ));
    }
    // Reuse the historical exact source/plane/closed-solid/field/extent guards on
    // the enclosing authored rectangle. This deliberately conservative bound also
    // rejects a collision that only its unrounded rectangular corners would cause.
    let sharp = super::Profile {
        points: profile.points.clone(),
    };
    let sharp_params = if pad {
        super::Params::Pad {
            height: extent,
            chamfer: 0.,
        }
    } else if through {
        super::Params::Through { chamfer: 0. }
    } else {
        super::Params::Pocket {
            depth: extent,
            chamfer: 0.,
        }
    };
    super::plan(source, faces, exit_faces, &sharp, &sharp_params)?;
    let region = region(source, faces)?;
    let rectangle = RoundedRectangle::new(&region, profile)?;
    let exit = if through {
        Some(self::region(source, exit_faces)?)
    } else {
        None
    };
    let extent = exit
        .as_ref()
        .map(|e| -dot(sub(e.origin, region.origin), region.normal))
        .unwrap_or(extent);
    if rim + base >= extent {
        return Err(unsupported(
            "rounded rim and base radii must leave positive straight-wall height",
        ));
    }
    // Only the inset blends can collapse a circular footprint corner.
    if (pad && rim >= profile.corner_radius) || (!pad && base >= profile.corner_radius) {
        return Err(unsupported(
            "rounded inset blend radius must be smaller than footprint corner radius",
        ));
    }
    let roles = [
        "faces",
        "surface",
        "exit_surface",
        "walls",
        "floor",
        "top",
        "fillet",
        "rim_fillet",
        "base_fillet",
        "corner_patch",
    ]
    .into_iter()
    .map(|r| (r.into(), vec![]))
    .collect();
    let mut b = Builder {
        source,
        mesh: source.clone(),
        region: &region,
        positions: vec![],
        roles,
        samples: BTreeMap::new(),
        provenance: BTreeMap::new(),
    };
    b.remove(&region);
    if let Some(exit) = &exit {
        b.remove(exit);
    }
    let start_d = if pad { base } else { rim };
    let opening = rectangle.row(start_d)?;
    inside(&region, source, &opening)?;
    let opening_row = b.row(&opening, 0., None)?;
    b.annulus(&region, &opening_row, false, "surface")?;
    let corners = rectangle.corner_edges();
    let mut row = opening_row.clone();
    let first = if pad { base } else { rim };
    if first > 0. {
        for i in 1..=n {
            let (s, c) = trig(i, n);
            let d = first * (1. - s);
            let h = if pad {
                first * (1. - c)
            } else {
                -first * (1. - c)
            };
            let next = b.row(&rectangle.row(d)?, h, None)?;
            blend_join(
                &mut b,
                &row,
                &next,
                if pad { "base_fillet" } else { "rim_fillet" },
                &corners,
            )?;
            row = next;
        }
    }
    let last = if pad { rim } else { base };
    let wall_h = if pad { extent - last } else { -extent + last };
    let next = b.row(&rectangle.row(0.)?, wall_h, None)?;
    b.join(&row, &next, "walls")?;
    row = next;
    if last > 0. {
        for i in 1..=n {
            let (s, c) = trig(i, n);
            let d = -last * (1. - c);
            let h = if i == n {
                if pad { extent } else { -extent }
            } else if pad {
                extent - last + last * s
            } else {
                -extent + last - last * s
            };
            let next = b.row(&rectangle.row(d)?, h, None)?;
            blend_join(
                &mut b,
                &row,
                &next,
                if pad { "rim_fillet" } else { "base_fillet" },
                &corners,
            )?;
            row = next;
        }
    }
    if let Some(exit) = &exit {
        b.annulus(exit, &row, true, "exit_surface")?;
    } else {
        b.cap(&row, if pad { "top" } else { "floor" })?;
    }
    finish(
        b,
        BTreeMap::from([("opening".into(), opening_row), ("terminal".into(), row)]),
    )
}

/// Circular normal sections on straight rim edges, sharing bounded miter corner
/// junctions (including supported concave plan corners). Corner junctions are not
/// spherical or rolling-ball patches. The original cap/wall fields stay exact.
pub fn plan_rim_fillet(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &RimFilletParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    segments(params.segments)?;
    let seed = super::plan_rim_chamfer(
        source,
        faces,
        &RimChamferParams {
            width: params.radius,
            boundary: params.boundary,
        },
    )?;
    let region = region_impl(source, faces, true)?;
    let lower = seed.vertex_roles["lower"].clone();
    let upper = seed.vertex_roles["upper"].clone();
    let p = lower
        .iter()
        .map(|v| region.project(source.vertices[v]))
        .collect::<Vec<_>>();
    let mut roles = seed.output_roles;
    let removed = roles.remove("chamfer").unwrap();
    roles
        .get_mut("faces")
        .unwrap()
        .retain(|f| !removed.contains(f));
    for name in ["fillet", "rim_fillet", "corner_patch"] {
        roles.insert(name.into(), vec![]);
    }
    let mut b = Builder {
        source,
        mesh: seed.topology,
        region: &region,
        positions: seed.positions,
        roles,
        samples: BTreeMap::new(),
        provenance: seed.provenance,
    };
    for f in removed {
        b.mesh.faces.remove(&f);
        b.mesh.game_attributes.uv1.remove(&f);
        b.mesh.game_attributes.colors.remove(&f);
        b.provenance.remove(&f);
    }
    // Preserve exact source samples at relocated lower vertices, as the legacy
    // rim planner does; interpolating these at their lowered positions is invalid.
    for &v in &lower {
        b.samples.insert(
            v,
            fields(source, &region, region.project(source.vertices[&v]))?,
        );
    }
    let mut row = lower.clone();
    let no_circular_corner_patches = vec![false; row.len()];
    for i in 1..=params.segments {
        let (s, c) = trig(i, params.segments);
        let next = if i == params.segments {
            upper.clone()
        } else {
            let d = -params.radius * (1. - c);
            let h = -params.radius + params.radius * s;
            let q = offset(&p, d)?;
            b.row(&q, h, None)?
        };
        blend_join(
            &mut b,
            &row,
            &next,
            "rim_fillet",
            &no_circular_corner_patches,
        )?;
        row = next;
    }
    finish(
        b,
        BTreeMap::from([("lower".into(), lower), ("upper".into(), upper)]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solid() -> PreciseOperationPlanV1 {
        profile_solid::build(
            &PreciseMeshV1::default(),
            &profile_solid::ProfileSource {
                outer: vec![[-3., -2.], [3., -2.], [3., 2.], [-3., 2.]],
                detail_roles: true,
                holes: vec![],
                material: 7,
                shading: FaceShading::Flat,
                colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 4]),
                uv1: true,
            },
            &profile_solid::Params::Draft {
                height: 3.,
                top_offset: 0.,
            },
        )
        .unwrap()
    }
    fn profile() -> Profile {
        Profile {
            points: vec![
                [-1., -0.5, 3.],
                [1., -0.5, 3.],
                [1., 0.5, 3.],
                [-1., 0.5, 3.],
            ],
            corner_radius: 0.25,
            corner_segments: 4,
        }
    }
    fn volume(m: &PreciseMeshV1) -> f64 {
        m.faces
            .values()
            .map(|f| {
                face_indices(m, f)
                    .unwrap()
                    .iter()
                    .map(|t| {
                        let [a, b, c] = t.map(|i| m.vertices[&f.vertices[i]]);
                        dot(a, cross(b, c)) / 6.
                    })
                    .sum::<f64>()
            })
            .sum()
    }
    fn closed(m: &PreciseMeshV1) {
        let mut edges = BTreeMap::new();
        for f in m.faces.values() {
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                edges
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_insert_with(Vec::new)
                    .push((f.vertices[i], f.vertices[j]));
            }
        }
        for owners in edges.values() {
            assert_eq!(owners.len(), 2);
            assert_eq!(owners[0], (owners[1].1, owners[1].0));
        }
        assert_eq!(
            m.vertices.len() as isize - edges.len() as isize + m.faces.len() as isize,
            2
        );
        validate(m).unwrap();
    }
    // Independent area of the inscribed circular-arc polygon; fixed centers mean
    // every interpolated section is another member of this quadratic family.
    fn area(w: f64, h: f64, r: f64, n: u32, d: f64) -> f64 {
        let cut = 4. - 2. * f64::from(n) * (std::f64::consts::FRAC_PI_2 / f64::from(n)).sin();
        (w + 2. * d) * (h + 2. * d) - cut * (r + d).powi(2)
    }
    fn swept_volume(w: f64, h: f64, r: f64, n: u32, rows: &[(f64, f64)]) -> f64 {
        rows.windows(2)
            .map(|pair| {
                let [(d0, z0), (d1, z1)] = [pair[0], pair[1]];
                (z1 - z0).abs()
                    * (area(w, h, r, n, d0)
                        + 4. * area(w, h, r, n, (d0 + d1) / 2.)
                        + area(w, h, r, n, d1))
                    / 6.
            })
            .sum()
    }
    fn expected_rows(extent: f64, rim: f64, base: f64, n: u32, pad: bool) -> Vec<(f64, f64)> {
        let first = if pad { base } else { rim };
        let last = if pad { rim } else { base };
        let sign = if pad { 1. } else { -1. };
        let mut rows = vec![(first, 0.)];
        if first > 0. {
            for j in 1..=n {
                let theta = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
                rows.push((
                    first * (1. - theta.sin()),
                    sign * first * (1. - theta.cos()),
                ));
            }
        }
        rows.push((0., sign * (extent - last)));
        if last > 0. {
            for j in 1..=n {
                let theta = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
                rows.push((
                    -last * (1. - theta.cos()),
                    sign * (extent - last + last * theta.sin()),
                ));
            }
        }
        rows
    }
    #[test]
    fn rounded_pocket_pad_and_through_have_independent_sampled_volume_and_closed_corners() {
        let source = solid();
        for pad in [false, true] {
            let params = if pad {
                Params::Pad {
                    height: 1.,
                    rim_radius: 0.1,
                    base_radius: 0.125,
                    segments: 4,
                }
            } else {
                Params::Pocket {
                    depth: 1.,
                    rim_radius: 0.1,
                    base_radius: 0.125,
                    segments: 4,
                }
            };
            let p = plan(
                &source.topology,
                &source.output_roles["top"],
                &[],
                &profile(),
                &params,
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            closed(&m);
            let integral = swept_volume(2., 1., 0.25, 4, &expected_rows(1., 0.1, 0.125, 4, pad));
            let expected = 72. + if pad { integral } else { -integral };
            assert!(
                (volume(&m) - expected).abs() < 1e-10,
                "{:?}: {} != {}",
                params,
                volume(&m),
                expected
            );
            assert_eq!(p.vertex_roles["opening"].len(), 20);
            assert_eq!(p.output_roles["walls"].len(), 20);
            assert_eq!(p.output_roles["fillet"].len(), 160);
            assert_eq!(p.output_roles["corner_patch"].len(), 128);
            for (v, position) in &source.topology.vertices {
                assert_eq!(m.vertices[v], *position);
            }
            for (id, f) in &source.topology.faces {
                if !source.output_roles["top"].contains(id) {
                    assert_eq!(m.faces[id], *f);
                }
            }
            for id in &p.output_roles["faces"] {
                assert_eq!(m.faces[id].material, 7);
                assert!(m.game_attributes.uv1.contains_key(id));
                assert!(
                    m.game_attributes.colors[id]
                        .iter()
                        .all(|c| *c == [0.25, 0.5, 0.75, 1.])
                );
            }
            assert!(
                p.positions
                    .iter()
                    .all(|r| source.topology.vertices[&r.anchor_vertex] == r.anchor)
            );
            assert_eq!(
                p.geometry_checks,
                vec![PreciseGeometryCheckV1::SolidOrientation]
            );
        }
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &source.output_roles["bottom"],
            &profile(),
            &Params::Through {
                rim_radius: 0.1,
                segments: 3,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        // A through hole changes Euler characteristic to zero.
        let removed = swept_volume(2., 1., 0.25, 4, &expected_rows(3., 0.1, 0., 3, false));
        assert!((volume(&m) - (72. - removed)).abs() < 1e-10);
        validate(&m).unwrap();
        assert!(p.output_roles["floor"].is_empty());
        assert!(p.output_roles["base_fillet"].is_empty());
        assert!(!p.output_roles["exit_surface"].is_empty());
    }
    #[test]
    fn exact_capsule_and_circle_tangencies_deduplicate_across_all_blend_rows() {
        let source = solid();
        for (w, h, count) in [(2., 1., 18), (1., 1., 16)] {
            let profile = Profile {
                points: vec![
                    [-w / 2., -h / 2., 3.],
                    [w / 2., -h / 2., 3.],
                    [w / 2., h / 2., 3.],
                    [-w / 2., h / 2., 3.],
                ],
                corner_radius: h / 2.,
                corner_segments: 4,
            };
            let p = plan(
                &source.topology,
                &source.output_roles["top"],
                &[],
                &profile,
                &Params::Pad {
                    height: 1.,
                    rim_radius: 0.1,
                    base_radius: 0.1,
                    segments: 3,
                },
            )
            .unwrap();
            assert_eq!(p.vertex_roles["opening"].len(), count);
            assert_eq!(p.vertex_roles["terminal"].len(), count);
            assert_eq!(p.output_roles["walls"].len(), count);
            let m = execute_reference(&p).unwrap();
            closed(&m);
            let expected =
                72. + swept_volume(w, h, h / 2., 4, &expected_rows(1., 0.1, 0.1, 3, true));
            assert!((volume(&m) - expected).abs() < 1e-10);
        }
    }
    #[test]
    fn concentric_arc_samples_and_circular_blend_sections_keep_authored_binary64() {
        let source = solid();
        let mut shape = profile();
        let x = 1.1234567890123;
        shape.points[1][0] = x;
        shape.points[2][0] = x;
        let radius = 0.1234567890123;
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &shape,
            &Params::Pocket {
                depth: 0.7654321098765,
                rim_radius: radius,
                base_radius: 0.08,
                segments: 4,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        // Tangency endpoints in opening and terminal rows come from the authored
        // right edge and exact f64 radii; intermediate points lie on each circle.
        let max_x = p.vertex_roles["opening"]
            .iter()
            .map(|v| m.vertices[v][0])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((max_x - (x + radius)).abs() < 1e-14);
        assert_ne!(max_x, f64::from(max_x as f32));
        let region = region(&source.topology, &source.output_roles["top"]).unwrap();
        let rect = RoundedRectangle::new(&region, &shape).unwrap();
        let generated = rect.row(radius).unwrap();
        for (q, c) in generated.iter().zip(&rect.centers) {
            assert!(
                ((q[0] - c[0]).hypot(q[1] - c[1]) - (shape.corner_radius + radius)).abs() < 1e-14
            );
        }
        // Actual published straight-edge section samples lie on a quarter
        // circle. These equations do not use the planner's trigonometric rows.
        let mut count = 0;
        for id in &p.output_roles["rim_fillet"] {
            for vertex in &m.faces[id].vertices {
                let q = m.vertices[vertex];
                if (q[1].abs() - 0.25).abs() < 1e-12 && q[0] >= x - 1e-12 {
                    let distance = (q[0] - (x + radius)).hypot(q[2] - (3. - radius));
                    assert!((distance - radius).abs() < 1e-12);
                    count += 1;
                }
            }
        }
        assert!(count >= 8);
        closed(&m);
    }
    #[test]
    fn circular_rim_sections_preserve_source_fields_and_have_independent_volume() {
        let source = solid();
        let radius = 0.125;
        let n = 4;
        let p = plan_rim_fillet(
            &source.topology,
            &source.output_roles["top"],
            &RimFilletParams {
                radius,
                segments: n,
                boundary: RimBoundary::Outer,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        closed(&m);
        let mut removed = 0.;
        let mut old = (0., -radius);
        for j in 1..=n {
            let theta = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
            let next = (-radius * (1. - theta.cos()), -radius + radius * theta.sin());
            let slab = (next.1 - old.1)
                * ((6. + 2. * old.0) * (4. + 2. * old.0)
                    + 4. * (6. + old.0 + next.0) * (4. + old.0 + next.0)
                    + (6. + 2. * next.0) * (4. + 2. * next.0))
                / 6.;
            removed += 24. * (next.1 - old.1) - slab;
            old = next;
        }
        assert!((volume(&m) - (72. - removed)).abs() < 1e-10);
        assert_eq!(p.output_roles["fillet"].len(), 16);
        assert!(p.output_roles["corner_patch"].is_empty());
        for (id, f) in &source.topology.faces {
            assert_eq!(m.faces[id].corner_uvs, f.corner_uvs);
            assert_eq!(
                m.game_attributes.uv1[id],
                source.topology.game_attributes.uv1[id]
            );
        }
        for (v, point) in &source.topology.vertices {
            if !p.vertex_roles["lower"].contains(v) {
                assert_eq!(m.vertices[v], *point);
            }
        }
    }
    #[test]
    fn nonrectangles_colliding_radii_and_invalid_sampling_reject_without_source_mutation() {
        let source = solid();
        let snapshot = source.topology.clone();
        let valid = Params::Pocket {
            depth: 1.,
            rim_radius: 0.1,
            base_radius: 0.1,
            segments: 3,
        };
        for params in [
            Params::Pocket {
                depth: 1.,
                rim_radius: 0.6,
                base_radius: 0.5,
                segments: 3,
            },
            Params::Pocket {
                depth: 1.,
                rim_radius: 0.1,
                base_radius: 0.25,
                segments: 3,
            },
            Params::Pocket {
                depth: 4.,
                rim_radius: 0.1,
                base_radius: 0.,
                segments: 3,
            },
            Params::Pocket {
                depth: 2.5,
                rim_radius: 2.,
                base_radius: 0.,
                segments: 3,
            },
            Params::Pad {
                height: 1.,
                rim_radius: 0.25,
                base_radius: 0.,
                segments: 3,
            },
            Params::Pocket {
                depth: 1.,
                rim_radius: 0.1,
                base_radius: 0.,
                segments: 17,
            },
            Params::Pocket {
                depth: 1.,
                rim_radius: f64::NAN,
                base_radius: 0.,
                segments: 3,
            },
        ] {
            assert!(
                plan(
                    &source.topology,
                    &source.output_roles["top"],
                    &[],
                    &profile(),
                    &params
                )
                .is_err(),
                "{params:?}"
            );
        }
        for mutate in 0..4 {
            let mut shape = profile();
            match mutate {
                0 => shape.points[2][0] += 0.01,
                1 => shape.corner_radius = 0.6,
                2 => shape.corner_segments = 1,
                _ => shape.points[1][2] += 0.01,
            }
            assert!(
                plan(
                    &source.topology,
                    &source.output_roles["top"],
                    &[],
                    &shape,
                    &valid
                )
                .is_err()
            );
        }
        assert_eq!(source.topology, snapshot);
    }
    #[test]
    fn clockwise_zero_blends_and_maximum_sampling_are_bounded() {
        let source = solid();
        let mut shape = profile();
        shape.points.reverse();
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &shape,
            &Params::Pocket {
                depth: 1.,
                rim_radius: 0.,
                base_radius: 0.,
                segments: 2,
            },
        )
        .unwrap();
        assert!(p.output_roles["fillet"].is_empty());
        assert!(
            (volume(&execute_reference(&p).unwrap()) - (72. - area(2., 1., 0.25, 4, 0.))).abs()
                < 1e-10
        );
        shape.corner_segments = 16;
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &shape,
            &Params::Pad {
                height: 1.,
                rim_radius: 0.1,
                base_radius: 0.1,
                segments: 16,
            },
        )
        .unwrap();
        assert_eq!(p.vertex_roles["opening"].len(), 68);
        assert_eq!(p.output_roles["fillet"].len(), 2 * 16 * 68);
        let m = execute_reference(&p).unwrap();
        closed(&m);
        let expected = 72. + swept_volume(2., 1., 0.25, 16, &expected_rows(1., 0.1, 0.1, 16, true));
        assert!((volume(&m) - expected).abs() < 1e-9);
    }
    #[test]
    fn capsule_radius_guard_keeps_one_ulp_and_rotated_authored_dimensions() {
        let source = solid();
        let mut shape = profile();
        shape.corner_radius = 0.5;
        let narrow = f64::from_bits(1f64.to_bits() - 1);
        shape.points[0][1] = -narrow / 2.;
        shape.points[1][1] = -narrow / 2.;
        shape.points[2][1] = narrow / 2.;
        shape.points[3][1] = narrow / 2.;
        let params = Params::Pocket {
            depth: 1.,
            rim_radius: 0.1,
            base_radius: 0.1,
            segments: 3,
        };
        assert!(
            plan(
                &source.topology,
                &source.output_roles["top"],
                &[],
                &shape,
                &params
            )
            .unwrap_err()
            .to_string()
            .contains("half its shorter edge")
        );
        let transform = |p: [f64; 3]| {
            [
                0.6 * p[0] + 0.8 * p[2] + 100.123456789,
                p[1] + 200.234567891,
                -0.8 * p[0] + 0.6 * p[2] + 300.345678912,
            ]
        };
        let mut mesh = source.topology.clone();
        for p in mesh.vertices.values_mut() {
            *p = transform(*p);
        }
        shape = profile();
        shape.points = shape.points.into_iter().map(transform).collect();
        shape.corner_radius = norm(sub(shape.points[3], shape.points[0])) / 2.;
        let p = plan(&mesh, &source.output_roles["top"], &[], &shape, &params).unwrap();
        assert_eq!(p.vertex_roles["opening"].len(), 18);
        let m = execute_reference(&p).unwrap();
        closed(&m);
        for (id, position) in &mesh.vertices {
            assert_eq!(m.vertices[id], *position);
        }
    }
    #[test]
    fn terminal_plane_uses_exact_authored_depth_instead_of_cancelling_base_radius() {
        let source = solid();
        let depth = 0.9876543210987_f64;
        let base = 0.2;
        assert_ne!((-depth + base) - base, -depth);
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &profile(),
            &Params::Pocket {
                depth,
                rim_radius: 0.05,
                base_radius: base,
                segments: 3,
            },
        )
        .unwrap();
        let region = region(&source.topology, &source.output_roles["top"]).unwrap();
        let rectangle = RoundedRectangle::new(&region, &profile()).unwrap();
        let floor = rectangle.row(-base).unwrap();
        for (vertex, point) in p.vertex_roles["terminal"].iter().zip(floor) {
            let expected = region.lift(point, -depth);
            assert_eq!(
                p.topology.vertices[vertex].map(f64::to_bits),
                expected.map(f64::to_bits)
            );
            let recipe = p.positions.iter().find(|r| r.vertex == *vertex).unwrap();
            assert_eq!(recipe.target.map(f64::to_bits), expected.map(f64::to_bits));
        }
    }
}
