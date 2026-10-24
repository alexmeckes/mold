//! Local explicit profiles on embedded planar trees. Every floor cell belongs to
//! one source edge or leaf, so stations never interpolate across unrelated arms.
use super::*;
mod blended;
mod circuit;
mod contour;
pub use blended::build_blended;
mod end_blend;
mod extended;
pub use end_blend::EndBlend;
mod prepare;
mod rounded;
mod shoulder;
mod taper;
use contour::shape;
use shoulder::shoulder_quads;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "QuadProfileNetworkParams")]
pub struct Params<S = f64> {
    pub width: S,
    pub floor_width: S,
    pub depth: S,
    pub support: Vec<S>,
    pub max_displacement: S,
    pub stations: Vec<Station<S>>,
    pub cap: Cap<S>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Station<S = f64> {
    pub vertex: VertexId,
    pub width: S,
    pub floor_width: S,
    pub depth: S,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cap<S = f64> {
    Square,
    Chamfer,
    /// Finite semicircle template. Angular coefficients are nearest multiples
    /// of 1/1024; normalized point error is at most sqrt(2)/2048.
    Rounded {
        segments: u32,
    },
    Taper {
        length: S,
    },
}
/// Explicit contour collars and optional taper pole placement. Legacy profiles
/// keep their original topology and deterministic fallback behavior.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefinedParams<S = f64> {
    pub profile: Params<S>,
    pub floor_collar: S,
    pub shoulder_collar: S,
    pub cap_pole: Option<S>,
}

/// Physical cross-section controls for a bounded single straight rib or channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallKnot<S = f64> {
    pub offset: S,
    pub depth: S,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvedParams<S = f64> {
    pub refined: RefinedParams<S>,
    pub wall_profile: Vec<WallKnot<S>>,
    pub end_blend: EndBlend<S>,
}

/// Expanded, explicitly versioned section policy. Physical wall knots are
/// normalized to the default section, then scaled at each authored station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtendedParams<S = f64> {
    pub section: CurvedParams<S>,
    /// Fractions across the physical shoulder collar, from the wall outward.
    pub shoulder_spacing: Vec<S>,
}

pub fn build_extended(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &ExtendedParams,
) -> Result<OperationPlan, ModelError> {
    if !(1..=256).contains(&faces.len())
        || !(1..=32).contains(&edges.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid(
            "extended network requires 1..256 distinct faces and 1..32 distinct graph edges",
        ));
    }
    validate_extended(p)?;
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("extended network source edge budget exceeded"));
    }
    let mut degrees = BTreeMap::<VertexId, usize>::new();
    for edge in edges {
        let e = source
            .edges
            .get(edge)
            .ok_or_else(|| invalid("missing network edge"))?;
        for v in e.vertices {
            *degrees.entry(v).or_default() += 1;
        }
    }
    if !degrees.is_empty() && degrees.values().all(|n| *n == 2) {
        return circuit::build(source, faces, edges, p);
    }
    let profile = &p.section.refined.profile;
    build_internal(
        source,
        faces,
        edges,
        profile,
        Some(&p.section.refined),
        Some(&p.section),
        true,
        Some(p),
    )
}

fn validate_extended(p: &ExtendedParams) -> Result<(), ModelError> {
    let profile = &p.section.refined.profile;
    let valid_section = |width: f64, floor: f64, depth: f64| {
        width.is_finite()
            && floor.is_finite()
            && depth.is_finite()
            && floor > 0.
            && width > floor
            && depth != 0.
            && depth.abs() <= profile.max_displacement
    };
    if !profile.max_displacement.is_finite()
        || profile.max_displacement <= 0.
        || !valid_section(profile.width, profile.floor_width, profile.depth)
        || profile.stations.len() > 33
        || profile
            .stations
            .iter()
            .any(|s| !valid_section(s.width, s.floor_width, s.depth))
    {
        return Err(invalid(
            "extended profiles require finite 0<floor_width<width, nonzero bounded signed depths, positive max_displacement and at most 33 stations",
        ));
    }
    let mut validation = p.section.clone();
    validation.refined.profile.stations.clear();
    validate_curved(&validation)?;
    validate_refined(&p.section.refined)?;
    if p.shoulder_spacing.len() > 8
        || p.shoulder_spacing
            .iter()
            .any(|f| !f.is_finite() || *f <= 0. || *f >= 1.)
        || p.shoulder_spacing.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "shoulder spacing requires at most eight increasing fractions inside (0,1)",
        ));
    }
    let profile = &p.section.refined.profile;
    if profile
        .stations
        .iter()
        .any(|s| s.depth / profile.depth <= 0.)
    {
        return Err(invalid(
            "extended station depths must retain the default depth sign",
        ));
    }
    Ok(())
}

pub fn build_curved(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &CurvedParams,
) -> Result<OperationPlan, ModelError> {
    if edges.len() != 1 {
        return Err(unsupported("curved profiles require one straight edge"));
    }
    validate_curved(p)?;
    build_internal(
        source,
        faces,
        edges,
        &p.refined.profile,
        Some(&p.refined),
        Some(p),
        false,
        None,
    )
}

fn validate_curved(p: &CurvedParams) -> Result<(), ModelError> {
    end_blend::validate(&p.end_blend)?;
    let profile = &p.refined.profile;
    if !profile.stations.is_empty() || !profile.support.is_empty() {
        return Err(unsupported(
            "curved profiles require no stations or legacy support fractions",
        ));
    }
    if !matches!(profile.cap, Cap::Taper { .. }) {
        return Err(unsupported(
            "curved profiles currently require finite taper caps",
        ));
    }
    let span = profile.width - profile.floor_width;
    if p.wall_profile.is_empty() || p.wall_profile.len() > 8 {
        return Err(invalid(
            "wall_profile requires 1..8 interior physical knots",
        ));
    }
    let mut last = 0.;
    let mut previous_depth_fraction = 1.;
    for knot in &p.wall_profile {
        if !knot.offset.is_finite()
            || knot.offset <= last
            || knot.offset >= span
            || !knot.depth.is_finite()
            || knot.depth / profile.depth <= 0.
            || knot.depth / profile.depth >= previous_depth_fraction
        {
            return Err(invalid(
                "wall knots need increasing offsets inside the wall and monotone signed depths strictly toward the source",
            ));
        }
        last = knot.offset;
        previous_depth_fraction = knot.depth / profile.depth;
    }
    // Reuse the complete refined bounds before enabling the new shape policy.
    validate_refined(&p.refined)?;
    if p.refined.cap_pole.is_some() {
        return Err(invalid(
            "curved profiles require refined.cap_pole null; use end_blend.pole",
        ));
    }
    Ok(())
}

pub fn build_refined(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &RefinedParams,
) -> Result<OperationPlan, ModelError> {
    validate_refined(p)?;
    build_internal(source, faces, edges, &p.profile, Some(p), None, false, None)
}
fn validate_refined(p: &RefinedParams) -> Result<(), ModelError> {
    for distance in [p.floor_collar, p.shoulder_collar] {
        if !distance.is_finite() || distance <= 0. {
            return Err(invalid("refined collars must be positive finite distances"));
        }
    }
    for (width, floor) in std::iter::once((p.profile.width, p.profile.floor_width))
        .chain(p.profile.stations.iter().map(|s| (s.width, s.floor_width)))
    {
        if p.floor_collar >= floor || p.shoulder_collar > width {
            return Err(invalid("refined collars exceed station width bounds"));
        }
    }
    if let Some(t) = p.cap_pole
        && (!t.is_finite()
            || !(0.25..=0.75).contains(&t)
            || !matches!(p.profile.cap, Cap::Taper { .. }))
    {
        return Err(invalid(
            "cap_pole requires taper and a finite fraction in [0.25,0.75]",
        ));
    }
    Ok(())
}
fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn area(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    cross2(sub(b, a), sub(c, a))
}
fn mix(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}
#[derive(Clone)]
struct Point {
    q: [f64; 2],
    z: f64,
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    build_internal(source, faces, edges, p, None, None, false, None)
}

// Keep legacy construction policies explicit so their replay geometry does not
// change when an extended policy adds controls.
#[allow(clippy::too_many_arguments)]
fn build_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &Params,
    refined: Option<&RefinedParams>,
    curved: Option<&CurvedParams>,
    blended: bool,
    extended: Option<&ExtendedParams>,
) -> Result<OperationPlan, ModelError> {
    let prepare::Prepared {
        boundary,
        retiring,
        parent,
        origin,
        x,
        y,
        normal,
        scale,
        nodes,
        adj,
        mouth,
    } = prepare::prepare(source, faces, edges, p)?;
    // Preserve the smooth structured cap on orthogonal contour charts. Its
    // collinear boundary corners are unsuitable for general oblique f32 arms;
    // those use the strictly convex six-quad policy instead.
    let grid_policy = extended.is_none()
        || adj.iter().all(|(v, ns)| {
            ns.iter().all(|b| {
                let d = sub(nodes[b].0, nodes[v].0);
                d[0].abs().min(d[1].abs()) <= d[0].hypot(d[1]) * 1e-12
            })
        });
    let project = |v: VertexId| {
        let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - origin[k]);
        [dot(d, x), dot(d, y)]
    };
    if extended.is_none() && curved.is_some() && mouth.is_some() {
        return Err(unsupported(
            "curved profiles do not support boundary mouths",
        ));
    }
    let blended_policy = if blended {
        Some(blended::DepthPolicy::with_mouth(
            &nodes,
            &adj,
            curved.unwrap(),
            extended.and(mouth),
        )?)
    } else {
        None
    };
    let section_depth = std::cell::Cell::new(if extended.is_some() { 1. } else { p.depth });
    let section_fraction = std::cell::Cell::new(1.);
    let endpoints = nodes.values().map(|(q, _)| *q).collect::<Vec<_>>();
    let curved_depth = |a: &Point| -> f64 {
        if let Some(policy) = &blended_policy {
            return if extended.is_some() {
                policy.scaled_depth(a.q, a.z * section_depth.get(), section_fraction.get())
            } else {
                policy.depth(a.q, section_depth.get())
            };
        }
        let Some(c) = curved else {
            return a.z;
        };
        let d = sub(endpoints[1], endpoints[0]);
        let length = d[0].hypot(d[1]);
        let u = d.map(|v| v / length);
        let relative = sub(a.q, endpoints[0]);
        let along = relative[0] * u[0] + relative[1] * u[1];
        let across = cross2(u, relative).abs();
        let outside = (-along).max(along - length).max(0.);
        let Cap::Taper {
            length: taper_length,
        } = p.cap
        else {
            return a.z;
        };
        let fade = (1. - outside / taper_length).clamp(0., 1.);
        let h = fade * fade * (3. - 2. * fade)
            - c.end_blend.tip_slope * fade * (1. - fade).powi(2)
            - c.end_blend.body_slope * fade * fade * (fade - 1.);
        let wall_depth = if across <= p.floor_width {
            p.depth
        } else {
            let mut previous = (0., p.depth);
            let mut depth = 0.;
            for knot in c
                .wall_profile
                .iter()
                .map(|k| (k.offset, k.depth))
                .chain(std::iter::once((p.width - p.floor_width, 0.)))
            {
                if across - p.floor_width <= knot.0 {
                    let f = (across - p.floor_width - previous.0) / (knot.0 - previous.0);
                    depth = previous.1 + f * (knot.1 - previous.1);
                    break;
                }
                previous = knot;
            }
            depth
        };
        wall_depth * h
    };
    let mut core_nodes = nodes.clone();
    if let Some(r) = refined {
        for (_, section) in core_nodes.values_mut() {
            section[1] -= r.floor_collar;
        }
    }
    let mut base = shape(&core_nodes, &adj, p, 0., mouth)?;
    if let (Some(r), Cap::Taper { length }) = (refined, &p.cap) {
        if r.floor_collar >= *length {
            return Err(invalid("floor collar must be smaller than taper length"));
        }
        // Inset the cap front as well as its side rails. Sample the authored
        // affine ramp rather than extending the inset contour to the old tip.
        for (cell, role) in &base.cells {
            if role == "tapers" {
                let center = base.points[cell[0]].clone();
                for index in [cell[2], cell[3]] {
                    let point = &mut base.points[index];
                    let fraction = r.floor_collar / length;
                    // Only the longitudinal component moves: half width was
                    // already inset through core_nodes.
                    let left = &nodes[&base.owners[index]];
                    let neighbor = adj[&base.owners[index]][0];
                    let direction = sub(nodes[&neighbor].0, left.0);
                    let norm = direction[0].hypot(direction[1]);
                    for (coordinate, direction) in point.q.iter_mut().zip(direction) {
                        *coordinate += direction / norm * r.floor_collar;
                    }
                    point.z = center.z * fraction;
                }
            }
        }
    }
    let outer = shape(&nodes, &adj, p, 1., mouth)?;
    if let Some(policy) = &blended_policy {
        policy.validate_runs(&outer)?;
    }
    let m = base.boundary.len();
    let n = boundary.len();
    if n < 2 * m && (extended.is_none() || mouth.is_some()) {
        return Err(unsupported(format!(
            "network needs at least {} boundary vertices for {} contour corners",
            2 * m,
            m
        )));
    }
    // Floor conversion introduces one midpoint per boundary segment. Keep an
    // explicit coarse/fine correspondence; shoulder topology is filled locally
    // rather than stretching a single band through concave branch pockets.
    let mut samples = (0..m).map(|i| (i, 0f64)).collect::<Vec<_>>();
    if blended && grid_policy {
        // One additional longitudinal station on each leaf rail is shared by
        // every profile band. The unchanged source rim is connected by the
        // independently sampled shoulder annulus.
        for (cell, role) in &base.cells {
            if role != "tapers" {
                continue;
            }
            for pair in [(cell[1], cell[2]), (cell[3], cell[4])] {
                let side = (0..m)
                    .find(|s| (base.boundary[*s], base.boundary[(*s + 1) % m]) == pair)
                    .ok_or_else(|| unsupported("missing blended cap rail"))?;
                samples.push((side, 0.5));
            }
        }
        samples.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    }
    while samples.len() < n / 2 && (extended.is_none() || mouth.is_some()) {
        let mut best = (0., 0);
        for i in 0..samples.len() {
            let (s, t) = samples[i];
            if mouth.is_some() && s < 2 {
                continue;
            }
            // New blended templates retain their exact cap boundary. Extra
            // source correspondence samples belong to longitudinal run rails.
            if blended {
                let a = base.owners[base.boundary[s]];
                let b = base.owners[base.boundary[(s + 1) % m]];
                if a == b && adj[&a].len() == 1 {
                    continue;
                }
            }
            let next = samples[(i + 1) % samples.len()];
            let end = if next.0 == s { next.1 } else { 1. };
            let d = sub(
                outer.points[outer.boundary[s]].q,
                outer.points[outer.boundary[(s + 1) % m]].q,
            );
            let score = d[0].hypot(d[1]) * (end - t);
            if score > best.0 {
                best = (score, i);
            }
        }
        let i = best.1;
        let (s, t) = samples[i];
        let next = samples[(i + 1) % samples.len()];
        let end = if next.0 == s { next.1 } else { 1. };
        samples.insert(i + 1, (s, (t + end) * 0.5));
    }
    let n = 2 * samples.len();
    let mut full = vec![];
    for i in 0..samples.len() {
        let (s, t) = samples[i];
        let next = samples[(i + 1) % samples.len()];
        let end = if next.0 == s { next.1 } else { 1. };
        full.push((s, t));
        full.push((s, (t + end) * 0.5));
    }
    let floor_triangles = base.cells.iter().map(|(c, _)| c.len()).sum::<usize>() + n / 2 - m;
    let blend_budget = curved.map_or(0, |c| {
        let boundary_vertices = if blended {
            14 * base
                .cells
                .iter()
                .filter(|(_, role)| role == "tapers")
                .count()
        } else {
            20
        };
        boundary_vertices * c.end_blend.row_spacing.len()
    });
    let extra_shoulder = extended.map_or(0, |e| e.shoulder_spacing.len());
    let generated_faces = n * extra_shoulder
        + blend_budget
        + 3 * floor_triangles
        + n * (curved.map_or(p.support.len(), |c| c.wall_profile.len())
            + if refined.is_some() { 8 } else { 4 });
    let source_triangles = source
        .faces
        .values()
        .map(|f| f.vertices.len() + 2 * f.hole_starts.len() - 2)
        .sum::<usize>();
    if source
        .faces
        .len()
        .saturating_sub(faces.len())
        .saturating_add(generated_faces)
        > 8192
        || source.vertices.len().saturating_add(
            n * extra_shoulder
                + blend_budget
                + 6 * floor_triangles
                + n * (curved.map_or(p.support.len(), |c| c.wall_profile.len())
                    + if refined.is_some() { 8 } else { 4 }),
        ) > 32768
        || source_triangles
            .saturating_sub(2 * faces.len())
            .saturating_add(2 * generated_faces)
            > 32768
    {
        return Err(unsupported(
            "network conservative generated topology budget exceeded",
        ));
    }
    let mut mesh = source.clone();
    for id in faces {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &retiring {
        mesh.vertices.remove(v);
    }
    let mut fields = quad_profile_graph::Fields::source(source, faces, &parent)?;
    let mut precise = BTreeMap::new();
    let mut generated = vec![];
    let mut add = |mesh: &mut PolyMesh, a: &Point| -> Result<VertexId, ModelError> {
        let target = std::array::from_fn(|k| {
            origin[k] + x[k] * a.q[0] + y[k] * a.q[1] + normal[k] * curved_depth(a)
        });
        let v = add_vertex(
            mesh,
            boundary_extrude::represented(target, scale).map_err(|e| {
                unsupported(format!("network placement {target:?} scale {scale}: {e}"))
            })?,
        )?;
        let disp = dot(
            std::array::from_fn(|k| f64::from(mesh.vertices[&v][k]) - origin[k]),
            normal,
        )
        .abs();
        if disp > p.max_displacement {
            return Err(unsupported(
                "network represented depth exceeds maximum displacement",
            ));
        }
        precise.insert(v, target);
        generated.push((v, a.q));
        Ok(v)
    };
    // Convex local polygons split into midpoint quads around a dyadic interior
    // point. Shared cell edges retain the exact authored node sections.
    let mut local = base.points.clone();
    let mut polygons = vec![];
    let mut boundary_splits = BTreeMap::new();
    for (s, t) in &samples {
        if *t == 0. {
            continue;
        }
        let a = base.boundary[*s];
        let b = base.boundary[(*s + 1) % m];
        let i = local.len();
        local.push(Point {
            q: mix(local[a].q, local[b].q, *t),
            z: local[a].z + (local[b].z - local[a].z) * t,
        });
        boundary_splits
            .entry((a, b))
            .or_insert_with(Vec::new)
            .push((*t, i));
    }
    for (cell, role) in &base.cells {
        let mut poly = vec![];
        for i in 0..cell.len() {
            let a = cell[i];
            let b = cell[(i + 1) % cell.len()];
            poly.push(a);
            if let Some(split) = boundary_splits.get(&(a, b)) {
                poly.extend(split.iter().map(|(_, i)| *i));
            }
        }

        let c = local.len();
        let count = (4 * poly.len()).next_power_of_two();
        let weighted = |k: usize| {
            poly.iter()
                .enumerate()
                .map(|(j, i)| {
                    local[*i].q[k]
                        * (count / poly.len() + usize::from(j < count % poly.len())) as f64
                })
                .sum::<f64>()
                / count as f64
        };
        let q = std::array::from_fn(weighted);
        let z = poly
            .iter()
            .enumerate()
            .map(|(j, i)| {
                local[*i].z * (count / poly.len() + usize::from(j < count % poly.len())) as f64
            })
            .sum::<f64>()
            / count as f64;
        local.push(Point { q, z });
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            if area(local[c].q, local[a].q, local[b].q) <= scale * scale * 1e-12 {
                return Err(unsupported(
                    "network local floor cell must be strictly convex",
                ));
            }
        }
        polygons.push((poly, c, role.clone()));
    }
    let mut verts = vec![];
    for a in &local {
        verts.push(add(&mut mesh, a)?);
    }
    let mut mids = BTreeMap::new();
    for (poly, _, _) in &polygons {
        for j in 0..poly.len() {
            let a = poly[j];
            let b = poly[(j + 1) % poly.len()];
            let pair = if a < b { (a, b) } else { (b, a) };
            if let std::collections::btree_map::Entry::Vacant(e) = mids.entry(pair) {
                e.insert(add(
                    &mut mesh,
                    &Point {
                        q: mix(local[a].q, local[b].q, 0.5),
                        z: (local[a].z + local[b].z) * 0.5,
                    },
                )?);
            }
        }
    }
    let mut floor_candidates = vec![];
    let mut cap_poles = vec![];
    for (poly, c, role) in polygons {
        let general = (0..poly.len())
            .map(|j| {
                let a = poly[j];
                let b = poly[(j + 1) % poly.len()];
                let d = poly[(j + poly.len() - 1) % poly.len()];
                let mid = |a, b| mids[&if a < b { (a, b) } else { (b, a) }];
                [verts[a], mid(a, b), verts[c], mid(d, a)]
            })
            .collect::<Vec<_>>();
        // Keep the original conforming fan available. Exactly collinear
        // quality-template stations can become slightly concave in f32 on an
        // oblique source, in which case that cap deterministically uses its fan.
        let quality = if let Some(c) = curved.filter(|_| role == "tapers") {
            if poly.len() != 5 && !(blended && poly.len() == 7) {
                return Err(unsupported(
                    "curved end blends require unsplit five-corner cap cells",
                ));
            }
            let cap_builder = if extended.is_some() && !grid_policy {
                extended::cap_quads
            } else if blended {
                end_blend::grid_quads
            } else {
                end_blend::quads
            };
            let mut blend = cap_builder(
                &mut mesh,
                &poly,
                &local,
                &verts,
                &mids,
                &c.end_blend,
                &mut add,
            )?;
            if extended.is_some()
                && grid_policy
                && blend
                    .quads
                    .iter()
                    .any(|q| !extended::represented_convex(*q, &mesh, origin, x, y))
            {
                blend = extended::cap_quads(
                    &mut mesh,
                    &poly,
                    &local,
                    &verts,
                    &mids,
                    &c.end_blend,
                    &mut add,
                )?;
            }
            cap_poles.extend(blend.poles);
            Some(blend.quads)
        } else if role == "tapers" && poly.len() == 5 {
            Some(taper::quads(
                &mut mesh,
                &poly,
                &local,
                &verts,
                &mids,
                refined.and_then(|r| r.cap_pole).unwrap_or(0.5),
                &mut add,
            )?)
        } else if role == "caps" && matches!(p.cap, Cap::Rounded { segments: 2 }) && poly.len() == 4
        {
            Some(rounded::quads(&poly, &verts, &mids)?.to_vec())
        } else {
            None
        };
        if refined.and_then(|r| r.cap_pole).is_some() && role == "tapers" && quality.is_none() {
            return Err(unsupported(
                "controlled taper poles require unsplit five-corner cap cells",
            ));
        }
        if curved.is_none()
            && refined.and_then(|r| r.cap_pole).is_some()
            && role == "tapers"
            && let Some(quads) = &quality
        {
            cap_poles.extend([quads[0][0], quads[3][0]]);
        }
        floor_candidates.push((role, quality, general));
    }
    let mut rings = vec![];
    let mut fractions = vec![0.];
    if let Some(c) = curved {
        fractions.extend(
            c.wall_profile
                .iter()
                .map(|k| k.offset / (p.width - p.floor_width)),
        );
    } else {
        fractions.extend(&p.support);
    }
    fractions.push(1.);
    // The first ring reuses the floor's exterior vertices and midpoints.
    let mut base_ring = vec![];
    for i in 0..samples.len() {
        let (s, t) = samples[i];
        let a = base.boundary[s];
        let b = base.boundary[(s + 1) % m];
        let id = if t == 0. {
            a
        } else {
            boundary_splits[&(a, b)]
                .iter()
                .find(|(v, _)| *v == t)
                .unwrap()
                .1
        };
        let next = samples[(i + 1) % samples.len()];
        let end = if next.0 == s { next.1 } else { 1. };
        let bid = if end == 1. {
            b
        } else {
            boundary_splits[&(a, b)]
                .iter()
                .find(|(v, _)| *v == end)
                .unwrap()
                .1
        };
        base_ring.push(verts[id]);
        base_ring.push(mids[&if id < bid { (id, bid) } else { (bid, id) }]);
    }
    rings.push(base_ring);
    let profile_start = usize::from(refined.is_some());
    let mut ring_shapes = vec![];
    if refined.is_some() {
        ring_shapes.push(shape(&nodes, &adj, p, 0., mouth)?);
    }
    for t in fractions.iter().skip(1) {
        ring_shapes.push(shape(&nodes, &adj, p, *t, mouth)?);
    }
    if let Some(r) = refined {
        let mut expanded = nodes.clone();
        for (_, section) in expanded.values_mut() {
            section[0] += r.shoulder_collar;
        }
        if let Some(e) = extended {
            for fraction in &e.shoulder_spacing {
                let mut intermediate = nodes.clone();
                for (_, section) in intermediate.values_mut() {
                    section[0] += r.shoulder_collar * fraction;
                }
                ring_shapes.push(shape(&intermediate, &adj, p, 1., mouth)?);
            }
        }
        ring_shapes.push(shape(&expanded, &adj, p, 1., mouth)?);
    }
    for (ring_index, sh) in ring_shapes.into_iter().enumerate() {
        if blended {
            let profile_index = ring_index + 1 - profile_start;
            section_fraction.set(if profile_index == 0 {
                1.
            } else {
                curved
                    .unwrap()
                    .wall_profile
                    .get(profile_index - 1)
                    .map_or(0., |k| k.depth / p.depth)
            });
            section_depth.set(if extended.is_some() {
                if profile_index == 0 {
                    1.
                } else {
                    curved
                        .unwrap()
                        .wall_profile
                        .get(profile_index - 1)
                        .map_or(0., |k| {
                            let t = k.offset / (p.width - p.floor_width);
                            (k.depth / p.depth) / (1. - t)
                        })
                }
            } else if profile_index == 0 {
                p.depth
            } else {
                curved
                    .unwrap()
                    .wall_profile
                    .get(profile_index - 1)
                    .map_or(0., |k| k.depth)
            });
        }
        let mut ring = vec![];
        for (s, u) in &full {
            let a = &sh.points[sh.boundary[*s]];
            let b = &sh.points[sh.boundary[(*s + 1) % m]];
            ring.push(add(
                &mut mesh,
                &Point {
                    q: mix(a.q, b.q, *u),
                    z: a.z + (b.z - a.z) * u,
                },
            )?);
        }
        rings.push(ring);
    }
    section_depth.set(0.);
    section_fraction.set(0.);
    let shoulders = shoulder_quads(
        &mut mesh,
        &boundary,
        rings.last().unwrap(),
        mouth.is_some(),
        &project,
        &mut add,
    )?;
    let mut floor = vec![];
    for (role, quality, general) in floor_candidates {
        if (curved.is_some() || refined.and_then(|r| r.cap_pole).is_some())
            && role == "tapers"
            && quality.as_ref().is_some_and(|qs| {
                qs.iter()
                    .any(|q| !convex_floor_quad(*q, &mesh, &precise, origin, x, y))
            })
        {
            return Err(unsupported(
                "controlled taper pole template is not convex in authored and represented geometry",
            ));
        }
        let quads = quality
            .filter(|quads| {
                quads
                    .iter()
                    .all(|q| convex_floor_quad(*q, &mesh, &precise, origin, x, y))
            })
            .unwrap_or(general);
        floor.extend(quads.into_iter().enumerate().map(|(index, q)| {
            let extra = curved.filter(|_| role == "tapers").map(|c| {
                let boundary_count = if blended && grid_policy { 14 } else { 10 };
                if index < boundary_count * c.end_blend.row_spacing.len() {
                    format!("end_row_{}", index / boundary_count)
                } else {
                    "end_blend_core".into()
                }
            });
            (q, role.clone(), extra)
        }));
    }
    // The fallback is subject to the same complete floor audit, followed by
    // the existing precision, winding, triangulation and surface validation.
    for (q, _, _) in &floor {
        if !convex_floor_quad(*q, &mesh, &precise, origin, x, y) {
            return Err(unsupported(
                "network floor quad must be convex in authored and represented geometry",
            ));
        }
    }

    fields.sample(source, faces, &project, generated)?;
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "floor",
        "walls",
        "shoulders",
        "junctions",
        "turns",
        "runs",
        "caps",
        "tapers",
        "mouths",
    ]
    .into_iter()
    .map(|s| (s.into(), vec![]))
    .collect();
    if curved.is_some() {
        for name in ["end_blend_rows", "end_blend_core"] {
            roles.insert(name.into(), vec![]);
        }
    }
    if refined.is_some() {
        roles.insert("floor_collar".into(), vec![]);
        roles.insert("shoulder_collar".into(), vec![]);
        roles.insert("shoulder_transition".into(), vec![]);
    }
    let mut emit =
        |q: [VertexId; 4], role: &str, extra: Option<String>| -> Result<(), ModelError> {
            let id =
                quad_profile_graph::append_face(&mut mesh, q, &parent, &fields, &precise, normal)?;
            roles.get_mut("faces").unwrap().push(id);
            roles.entry(role.into()).or_default().push(id);
            if role == "floor_collar" {
                roles.get_mut("floor").unwrap().push(id);
            }
            if role == "shoulder_collar" {
                roles.get_mut("shoulders").unwrap().push(id);
            }
            if let Some(extra) = extra {
                roles.entry(extra).or_default().push(id);
            }
            Ok(())
        };
    let mut end_roles = Vec::new();
    for (index, (q, role, extra)) in floor.into_iter().enumerate() {
        emit(q, "floor", Some(role))?;
        if let Some(extra) = extra {
            end_roles.push((index, extra));
        }
    }
    for k in 0..rings.len() - 1 {
        for i in 0..n {
            if mouth.is_some() && i < 4 {
                continue;
            }
            emit(
                [
                    rings[k][(i + 1) % n],
                    rings[k][i],
                    rings[k + 1][i],
                    rings[k + 1][(i + 1) % n],
                ],
                if refined.is_some() && k == 0 {
                    "floor_collar"
                } else if refined.is_some() && k >= profile_start + fractions.len() - 1 {
                    "shoulder_collar"
                } else {
                    "walls"
                },
                if k >= profile_start && k < profile_start + fractions.len() - 1 {
                    Some(format!("profile_{}", k - profile_start))
                } else {
                    None
                },
            )?;
        }
    }
    for q in shoulders {
        emit(
            q,
            "shoulders",
            refined.map(|_| "shoulder_transition".into()),
        )?;
    }
    for (index, extra) in end_roles {
        let id = roles["faces"][index];
        roles.entry(extra.clone()).or_default().push(id);
        if extra.starts_with("end_row_") {
            roles.entry("end_blend_rows".into()).or_default().push(id);
        }
    }
    let used = mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for v in precise.keys() {
        if !used.contains(v) {
            mesh.vertices.remove(v);
        }
    }
    if let Some(v) = mouth {
        mesh.vertices.remove(&v);
    }
    if mesh.faces.len() > 8192 || mesh.vertices.len() > 32768 {
        return Err(unsupported("network generated topology budget exceeded"));
    }
    let ids = roles["faces"].clone();
    boundary_resample::audit(&mesh, &precise, &ids).map_err(|e| {
        unsupported(format!(
            "network final precision audit: {e}{}",
            if extended.is_some() {
                extended::precision_context(&mesh, &precise, &ids)
            } else {
                String::new()
            }
        ))
    })?;
    rebuild_edges(&mut mesh)?;
    let provenance = ids.iter().map(|id| (*id, faces.to_vec())).collect();
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    if refined.is_some() {
        plan.vertex_roles.insert(
            if blended {
                "end_grid_controls"
            } else {
                "cap_poles"
            }
            .into(),
            cap_poles,
        );
    }
    for (index, ring) in rings.iter().enumerate() {
        let i = index.saturating_sub(profile_start);
        let ring_name = if refined.is_some() && index == 0 {
            "floor_collar".to_string()
        } else if refined.is_some() && index >= profile_start + fractions.len() {
            "shoulder_collar".to_string()
        } else {
            format!("profile_{i}")
        };
        if extended.is_some() && index >= profile_start + fractions.len() {
            let row = index - profile_start - fractions.len();
            plan.vertex_roles.insert(
                format!("shoulder_row_{row}"),
                ring.iter()
                    .copied()
                    .filter(|v| plan.topology.vertices.contains_key(v))
                    .collect(),
            );
            let pairs = (0..n)
                .filter(|j| mouth.is_none() || *j >= 4)
                .map(|j| key([ring[j], ring[(j + 1) % n]]))
                .collect();
            boundary_extrude::install_edge_role(&mut plan, &format!("shoulder_row_{row}"), &pairs);
        }
        plan.vertex_roles.insert(
            ring_name.clone(),
            ring.iter()
                .copied()
                .filter(|v| plan.topology.vertices.contains_key(v))
                .collect(),
        );
        let pairs = (0..n)
            .filter(|j| mouth.is_none() || i == 0 || *j >= 4)
            .map(|j| key([ring[j], ring[(j + 1) % n]]))
            .collect();
        boundary_extrude::install_edge_role(&mut plan, &ring_name, &pairs);
        if index > profile_start && index < profile_start + fractions.len() - 1 {
            plan.vertex_roles.insert(
                format!("support_{}", i - 1),
                ring.iter()
                    .copied()
                    .filter(|v| plan.topology.vertices.contains_key(v))
                    .collect(),
            );
            boundary_extrude::install_edge_role(&mut plan, &format!("support_{}", i - 1), &pairs);
        }
    }
    for (role, degree) in [("junctions", 3), ("turns", 2)] {
        let vs = adj
            .iter()
            .filter(|(v, ns)| {
                if degree == 3 {
                    ns.len() >= 3
                } else {
                    ns.len() == 2
                        && cross2(
                            sub(nodes[&ns[0]].0, nodes[v].0),
                            sub(nodes[&ns[1]].0, nodes[v].0),
                        )
                        .abs()
                            > scale * scale * 1e-8
                }
            })
            .map(|(v, _)| verts[*base.owners.iter().position(|a| a == v).as_ref().unwrap()])
            .collect::<Vec<_>>();
        plan.vertex_roles.insert(role.into(), vs.clone());
        let fs = plan.output_roles["floor"]
            .iter()
            .copied()
            .filter(|id| {
                plan.topology.faces[id]
                    .vertices
                    .iter()
                    .any(|v| vs.contains(v))
            })
            .collect();
        plan.output_roles.insert(role.into(), fs);
    }
    let mut uses = BTreeMap::new();
    for id in &plan.output_roles["faces"] {
        let f = &plan.topology.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            *uses
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0usize) += 1;
        }
    }
    let pairs = uses
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(p, _)| p)
        .collect::<BTreeSet<_>>();
    plan.vertex_roles.insert(
        "boundary".into(),
        pairs
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    boundary_extrude::install_edge_role(&mut plan, "boundary", &pairs);
    let mouth_pairs = if mouth.is_some() {
        let original = source
            .edges
            .values()
            .map(|e| key(e.vertices))
            .collect::<BTreeSet<_>>();
        pairs.difference(&original).copied().collect()
    } else {
        BTreeSet::new()
    };
    let mouth_vertices = mouth_pairs
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    plan.vertex_roles
        .insert("mouths".into(), mouth_vertices.iter().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "mouths", &mouth_pairs);
    let mf = plan.output_roles["faces"]
        .iter()
        .copied()
        .filter(|id| {
            plan.topology.faces[id]
                .vertices
                .iter()
                .any(|v| mouth_vertices.contains(v))
        })
        .collect();
    plan.output_roles.insert("mouths".into(), mf);
    Ok(plan)
}

fn convex_floor_quad(
    q: [VertexId; 4],
    mesh: &PolyMesh,
    precise: &BTreeMap<VertexId, [f64; 3]>,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
) -> bool {
    for represented in [false, true] {
        let ps = q.map(|v| {
            let target = if represented {
                mesh.vertices[&v].map(f64::from)
            } else {
                precise[&v]
            };
            let d = std::array::from_fn(|k| target[k] - origin[k]);
            [dot(d, x), dot(d, y)]
        });
        let span = ps
            .iter()
            .flat_map(|a| {
                ps.iter().map(move |b| {
                    let d = sub(*a, *b);
                    d[0] * d[0] + d[1] * d[1]
                })
            })
            .fold(0., f64::max);
        if (0..4)
            .any(|i| area(ps[i], ps[(i + 1) % 4], ps[(i + 2) % 4]) < -64. * f64::EPSILON * span)
        {
            return false;
        }
    }
    true
}
