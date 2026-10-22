//! XY profile offsets and convex hollow extrusions. Host offset construction,
//! GPU literal positions; no arbitrary mesh shelling or implicit topology repair.
use super::*;
fn boundary(source: &PolyMesh, face: FaceId) -> Result<Vec<[f64; 2]>, ModelError> {
    let f = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing profile"))?;
    if !f.hole_starts.is_empty()
        || f.quad_diagonal.is_some()
        || source
            .faces
            .iter()
            .any(|(id, g)| *id != face && g.vertices.iter().any(|v| f.vertices.contains(v)))
        || f.vertices.iter().any(|v| source.vertices[v][2] != 0.)
    {
        return Err(unsupported(
            "profile tool requires an isolated ordinary convex XY face at z=0 without holes",
        ));
    }
    let p = f
        .vertices
        .iter()
        .map(|v| {
            [
                f64::from(source.vertices[v][0]),
                f64::from(source.vertices[v][1]),
            ]
        })
        .collect::<Vec<_>>();
    for i in 0..p.len() {
        let a = p[i];
        let b = p[(i + 1) % p.len()];
        let c = p[(i + 2) % p.len()];
        if (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) <= 0. {
            return Err(unsupported(
                "profile tool requires strictly convex counterclockwise boundary",
            ));
        }
    }
    Ok(p)
}
fn shifted(p: &[[f64; 2]], distance: f32) -> Result<Vec<[f64; 2]>, ModelError> {
    if !distance.is_finite() {
        return Err(invalid("profile offset must be finite"));
    }
    if distance == 0. {
        return Ok(p.to_vec());
    }
    if p.iter()
        .flatten()
        .any(|v| v.abs() > f64::from(distance.abs()) * 1e8)
    {
        return Err(unsupported(
            "profile offset exceeds distance-relative coordinate audit range 1e8",
        ));
    }
    let mut lines = vec![];
    for i in 0..p.len() {
        let q = p[(i + 1) % p.len()];
        let d = [q[0] - p[i][0], q[1] - p[i][1]];
        let l = d[0].hypot(d[1]);
        let n = [d[1] / l, -d[0] / l];
        lines.push(n);
    }
    let mut out = vec![];
    for i in 0..p.len() {
        let a = lines[(i + p.len() - 1) % p.len()];
        let b = lines[i];
        let det = a[0] * b[1] - a[1] * b[0];
        if det.abs() < 1e-8 {
            return Err(unsupported("profile offset has an ambiguous corner"));
        }
        let x = [
            p[i][0] + f64::from(distance) * (b[1] - a[1]) / det,
            p[i][1] + f64::from(distance) * (a[0] - b[0]) / det,
        ];
        if lines.iter().enumerate().any(|(j, n)| {
            n[0] * (x[0] - p[j][0]) + n[1] * (x[1] - p[j][1]) - f64::from(distance)
                > 1e-9 * f64::from(distance.abs())
        }) {
            return Err(unsupported(
                "offset crosses profile medial axis; topology change is unsupported",
            ));
        }
        out.push(x);
    }
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        if (out[j][0] - out[i][0]) * (p[j][0] - p[i][0])
            + (out[j][1] - out[i][1]) * (p[j][1] - p[i][1])
            <= 0.
        {
            return Err(unsupported("offset collapses or reverses a profile edge"));
        }
    }
    Ok(out)
}
fn literal(id: VertexId, p: [f64; 3], scale: f64) -> Result<PositionRecipe, ModelError> {
    let q = p.map(|x| x as f32);
    if p.iter()
        .zip(q)
        .any(|(x, y)| !y.is_finite() || (x - f64::from(y)).abs() > scale * 2e-6)
    {
        return Err(unsupported(
            "profile construction exceeds f32 extent-relative error bound",
        ));
    }
    Ok(PositionRecipe {
        vertex: id,
        terms: vec![],
        matrix: IDENTITY,
        offset: q,
    })
}
pub(crate) fn offset(
    source: &PolyMesh,
    _out: &mut PolyMesh,
    face: FaceId,
    distance: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    let p = boundary(source, face)?;
    let q = shifted(&p, distance)?;
    let scale = p
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let b = p[(i + 1) % p.len()];
            (a[0] - b[0]).hypot(a[1] - b[1])
        })
        .fold(f64::INFINITY, f64::min)
        .min(f64::from(distance.abs()).max(f64::MIN_POSITIVE));
    for (id, p) in source.faces[&face].vertices.iter().zip(q) {
        recipes.insert(*id, literal(*id, [p[0], p[1], 0.], scale)?);
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn hollow(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    height: f32,
    wall: f32,
    floor: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !height.is_finite()
        || !wall.is_finite()
        || !floor.is_finite()
        || height <= 0.
        || wall <= 0.
        || floor < 0.
        || floor >= height
    {
        return Err(invalid(
            "hollow extrusion requires height > floor >= 0 and wall > 0",
        ));
    }
    let outer = boundary(source, face)?;
    let inner = shifted(&outer, -wall)?;
    let sf = &source.faces[&face];
    let n = outer.len();
    let mut rings = vec![sf.vertices.clone()];
    for (points, z) in [(&outer, height), (&inner, height), (&inner, floor)] {
        let mut ring = vec![];
        for p in points {
            let id = add_vertex(out, [0.; 3])?;
            recipes.insert(
                id,
                literal(id, [p[0], p[1], f64::from(z)], f64::from(wall.min(height)))?,
            );
            ring.push(id);
        }
        rings.push(ring);
    }
    out.faces.remove(&face);
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    let mut add = |out: &mut PolyMesh,
                   vs: Vec<VertexId>,
                   name: &str,
                   holes: bool|
     -> Result<(), ModelError> {
        let uv = vs
            .iter()
            .map(|id| {
                let p = recipes[id].offset;
                if recipes[id].terms.is_empty() {
                    [p[0], p[1]]
                } else {
                    let p = source.vertices[id];
                    [p[0], p[1]]
                }
            })
            .collect();
        let uv = if name.ends_with("walls") {
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        } else {
            uv
        };
        let id = add_face(out, vs, uv, sf.material)?;
        let f = out.faces.get_mut(&id).unwrap();
        f.shading = sf.shading;
        if holes {
            f.hole_starts = vec![n as u32];
            f.hole_names = vec!["cavity".into()];
        }
        provenance.insert(id, vec![face]);
        roles.entry(name.into()).or_default().push(id);
        roles.entry("faces".into()).or_default().push(id);
        Ok(())
    };
    let mut rim = rings[1].clone();
    rim.extend(rings[2].iter().rev());
    add(out, rim, "rim", true)?;
    if floor > 0. {
        add(
            out,
            rings[0].iter().rev().copied().collect(),
            "bottom",
            false,
        )?;
        add(out, rings[3].clone(), "floor", false)?;
    } else {
        let mut bottom = rings[0].iter().rev().copied().collect::<Vec<_>>();
        bottom.extend(&rings[3]);
        add(out, bottom, "bottom", true)?;
    }
    for i in 0..n {
        let j = (i + 1) % n;
        add(
            out,
            vec![rings[0][i], rings[0][j], rings[1][j], rings[1][i]],
            "outer_walls",
            false,
        )?;
        add(
            out,
            vec![rings[3][j], rings[3][i], rings[2][i], rings[2][j]],
            "inner_walls",
            false,
        )?;
    }
    Ok(roles)
}

/// Offset oriented XY profile loops with straight miter corners, preserving topology.
/// The outer loop must be CCW and holes CW. Positive distance expands material:
/// the outline expands and holes contract. Counts and corner order are unchanged.
/// Rejects collinear/near-parallel corners, any continuous collision or collapse,
/// and unsupported f32 reconstruction. This helper does not create mesh IDs.
pub fn offset_profile_loops(
    loops: &[Vec<[f32; 2]>],
    distance: f32,
) -> Result<Vec<Vec<[f32; 2]>>, ModelError> {
    if !distance.is_finite() {
        return Err(invalid("profile miter offset must be finite"));
    }
    if loops.is_empty()
        || loops.len() > 17
        || loops
            .iter()
            .any(|p| !(3..=64).contains(&p.len()) || p.iter().flatten().any(|x| !x.is_finite()))
    {
        return Err(unsupported(
            "miter profile requires an outer loop and at most 16 holes, each with 3..64 finite corners",
        ));
    }
    let validate = |rings: &[Vec<[f32; 2]>]| -> Result<(), ModelError> {
        let mut p = vec![];
        let mut ranges = vec![];
        for (i, ring) in rings.iter().enumerate() {
            let start = p.len();
            p.extend(ring.iter().copied());
            ranges.push(start..p.len());
            let origin = ring[0].map(f64::from);
            let area = (0..ring.len())
                .map(|k| {
                    let a = ring[k].map(f64::from);
                    let b = ring[(k + 1) % ring.len()].map(f64::from);
                    cross(sub(a, origin), sub(b, origin))
                })
                .sum::<f64>();
            if !area.is_finite() || (i == 0 && area <= 0.) || (i > 0 && area >= 0.) {
                return Err(unsupported(
                    "miter profile requires CCW outer and CW hole loops without orientation reversal",
                ));
            }
        }
        profile::check(&p, &ranges)
    };
    validate(loops)?;
    let mut output = vec![];
    for p in loops {
        let p64 = p.iter().map(|a| a.map(f64::from)).collect::<Vec<_>>();
        let mut normals = vec![];
        let mut minimum_edge = f64::INFINITY;
        for i in 0..p.len() {
            let d = sub(p64[(i + 1) % p.len()], p64[i]);
            let length = d[0].hypot(d[1]);
            minimum_edge = minimum_edge.min(length);
            normals.push([d[1] / length, -d[0] / length]);
        }
        let precision_scale = if distance == 0. {
            minimum_edge
        } else {
            minimum_edge.min(f64::from(distance.abs()))
        };
        if distance != 0.
            && p64
                .iter()
                .flatten()
                .any(|x| x.abs() > f64::from(distance.abs()) * 1e8)
        {
            return Err(unsupported(
                "miter profile exceeds distance-relative coordinate audit range 1e8",
            ));
        }
        let mut q = vec![];
        for i in 0..p.len() {
            let a = normals[(i + p.len() - 1) % p.len()];
            let b = normals[i];
            let det = cross(a, b);
            if !det.is_finite() || det.abs() < 1e-8 {
                return Err(unsupported(
                    "miter profile has a collinear or near-parallel corner",
                ));
            }
            let point = [
                p64[i][0] + f64::from(distance) * (b[1] - a[1]) / det,
                p64[i][1] + f64::from(distance) * (a[0] - b[0]) / det,
            ];
            let rounded = point.map(|x| x as f32);
            if point
                .iter()
                .zip(rounded)
                .any(|(x, y)| !y.is_finite() || (x - f64::from(y)).abs() > precision_scale * 2e-6)
            {
                return Err(unsupported(
                    "miter profile exceeds f32 distance/edge-relative error bound",
                ));
            }
            q.push(rounded);
        }
        for i in 0..p.len() {
            let j = (i + 1) % p.len();
            let before = sub(p64[j], p64[i]);
            let after = sub(q[j].map(f64::from), q[i].map(f64::from));
            if dot(before, after) <= dot(before, before) * 1e-10 {
                return Err(unsupported(
                    "miter offset collapses or reverses a profile edge",
                ));
            }
            let k = (j + 1) % p.len();
            let before_turn = cross(before, sub(p64[k], p64[j]));
            let after_turn = cross(after, sub(q[k].map(f64::from), q[j].map(f64::from)));
            if before_turn * after_turn <= 0. {
                return Err(unsupported(
                    "miter offset loses a corner during f32 reconstruction",
                ));
            }
        }
        output.push(q);
    }
    validate(&output)?;
    // Endpoint checks alone can miss holes that pass through each other and end
    // disjoint. Certify the whole linear corner motion, including rounded output.
    let mut edges = vec![];
    for (r, ring) in loops.iter().enumerate() {
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            edges.push((r, i, j));
        }
    }
    for (index, &(r, i, j)) in edges.iter().enumerate() {
        for &(s, k, l) in &edges[index + 1..] {
            if r == s && (i == k || i == l || j == k || j == l) {
                continue;
            }
            let before =
                [loops[r][i], loops[r][j], loops[s][k], loops[s][l]].map(|p| p.map(f64::from));
            let after =
                [output[r][i], output[r][j], output[s][k], output[s][l]].map(|p| p.map(f64::from));
            if moving_edges_touch(before, after) {
                return Err(unsupported(
                    "miter offset crosses a topology event (boundary collision, split or hole merger)",
                ));
            }
        }
    }
    Ok(output)
}
fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn moving_edges_touch(p: [[f64; 2]; 4], q: [[f64; 2]; 4]) -> bool {
    let v = std::array::from_fn::<_, 4, _>(|i| sub(q[i], p[i]));
    for [a, b, c] in [[0, 1, 2], [0, 1, 3], [2, 3, 0], [2, 3, 1]] {
        let e = sub(p[b], p[a]);
        let f = sub(v[b], v[a]);
        let g = sub(p[c], p[a]);
        let h = sub(v[c], v[a]);
        let coefficients = [cross(e, g), cross(e, h) + cross(f, g), cross(f, h)];
        let scale = coefficients.iter().map(|x| x.abs()).fold(0., f64::max);
        let mut times = vec![0., 1.];
        if scale == 0. {
            // Always collinear: projected overlap may begin between endpoints.
            for endpoint in [a, b] {
                for axis in 0..2 {
                    let denominator = v[c][axis] - v[endpoint][axis];
                    if denominator != 0. {
                        times.push((p[endpoint][axis] - p[c][axis]) / denominator);
                    }
                }
            }
        } else {
            let [c0, c1, c2] = coefficients.map(|x| x / scale);
            if c2.abs() < 1e-14 {
                if c1.abs() > 1e-14 {
                    times.push(-c0 / c1);
                } else if c0.abs() < 1e-12 {
                    return true;
                }
            } else {
                let discriminant = c1 * c1 - 4. * c2 * c0;
                if discriminant >= -1e-12 {
                    let root = discriminant.max(0.).sqrt();
                    times.extend([(-c1 - root) / (2. * c2), (-c1 + root) / (2. * c2)]);
                }
            }
        }
        for t in times {
            if !(-1e-12..=1. + 1e-12).contains(&t) {
                continue;
            }
            let at = |i: usize| [p[i][0] + t * v[i][0], p[i][1] + t * v[i][1]];
            let edge = sub(at(b), at(a));
            let relative = sub(at(c), at(a));
            let length2 = dot(edge, edge);
            let tolerance = length2.max(dot(relative, relative)) * 1e-10;
            if cross(edge, relative).abs() <= tolerance
                && dot(relative, edge) >= -tolerance
                && dot(relative, edge) <= length2 + tolerance
            {
                return true;
            }
        }
    }
    false
}
