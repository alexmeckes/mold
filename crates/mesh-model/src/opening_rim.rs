//! Complete aperture rims with shared mitered corners.
//! The legacy entry point retains its rectangular contract.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Chamfer,
    Round,
}
/// Corner joins are explicit: round describes the side cross-section only.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Corners {
    Miter,
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] as f64 - b[k] as f64)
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
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}
fn near(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    dot(
        std::array::from_fn(|k| a[k] - b[k]),
        std::array::from_fn(|k| a[k] - b[k]),
    ) < eps * eps
}
// Interpolate the represented source triangles, never infer a global UV chart.
fn weights(
    source: &PolyMesh,
    f: &PolyFace,
    p: [f32; 3],
    eps: f64,
) -> Result<Vec<(usize, f32)>, ModelError> {
    for t in face_triangles(source, f)? {
        let a = source.vertices[&f.vertices[t[0]]];
        let u = sub(source.vertices[&f.vertices[t[1]]], a);
        let v = sub(source.vertices[&f.vertices[t[2]]], a);
        let q = sub(p, a);
        let (aa, ab, bb, aq, bq) = (dot(u, u), dot(u, v), dot(v, v), dot(u, q), dot(v, q));
        let d = aa * bb - ab * ab;
        let x = (bb * aq - ab * bq) / d;
        let y = (aa * bq - ab * aq) / d;
        if [1. - x - y, x, y].iter().all(|w| *w >= -eps) {
            return Ok(vec![
                (t[0], (1. - x - y) as f32),
                (t[1], x as f32),
                (t[2], y as f32),
            ]);
        }
    }
    Err(unsupported(
        "opening rim moved corner lies outside its represented source chart",
    ))
}
pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: Profile,
) -> Result<OperationPlan, ModelError> {
    build_impl(
        source,
        face,
        hole,
        width,
        segments,
        profile,
        Mode::Rectangular,
    )
}
pub(crate) fn build_shaped(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: Profile,
    _corners: Corners,
) -> Result<OperationPlan, ModelError> {
    build_impl(source, face, hole, width, segments, profile, Mode::Shaped)
}
pub(crate) fn build_edited(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: Profile,
    _corners: Corners,
) -> Result<OperationPlan, ModelError> {
    build_impl(source, face, hole, width, segments, profile, Mode::Edited)
}

enum Mode {
    Rectangular,
    Shaped,
    Edited,
}
type BandTraversal = (
    Vec<FaceId>,
    BTreeMap<VertexId, VertexId>,
    BTreeMap<VertexId, usize>,
    BTreeSet<FaceId>,
    Vec<Vec<FaceId>>,
);

// Walk matching quad bands, including an untouched finished far mouth. Every
// layer shares its exact corner IDs; no coordinate weld or chart inference.
fn edited_bands(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    ids: &[VertexId],
    n: [f64; 3],
    width: f32,
    eps: f64,
) -> Result<BandTraversal, ModelError> {
    let count = ids.len();
    let mut ring = ids.to_vec();
    let mut previous = vec![face; count];
    let mut visited = BTreeSet::new();
    let mut walls = vec![face; count];
    let mut bottoms = BTreeMap::new();
    let mut replace = BTreeMap::new();
    let mut removed = BTreeSet::new();
    let mut consumed = vec![vec![]; count];
    let mut cut = false;
    let mut straight = true;
    let mut last_z = 0.;
    for _ in 0..=128 {
        let mut layer = vec![];
        let mut next = vec![None; count];
        let mut opposite = None;
        for i in 0..count {
            let j = (i + 1) % count;
            let pair = key([ring[i], ring[j]]);
            let adjacent = source
                .faces
                .iter()
                .filter(|(id, f)| {
                    **id != previous[i]
                        && f.boundary_corner_pairs().is_ok_and(|ps| {
                            ps.iter()
                                .any(|&(a, b)| key([f.vertices[a], f.vertices[b]]) == pair)
                        })
                })
                .collect::<Vec<_>>();
            if adjacent.len() != 1 {
                return Err(unsupported(
                    "edited opening rim requires closed matching quad bands",
                ));
            }
            let (&id, f) = adjacent[0];
            if f.rings()?.iter().skip(1).enumerate().any(|(h, r)| {
                f.hole_names[h] == hole && r.len() == count && r.iter().all(|v| ring.contains(v))
            }) {
                if opposite.is_some_and(|other| other != id) {
                    return Err(unsupported(
                        "edited opening rim needs one opposite named cap",
                    ));
                }
                opposite = Some(id);
                continue;
            }
            if f.vertices.len() != 4
                || !f.hole_starts.is_empty()
                || f.quad_diagonal.is_some()
                || visited.contains(&id)
            {
                return Err(unsupported(
                    "edited opening rim requires planar matching quad bands",
                ));
            }
            let a = f.vertices.iter().position(|v| *v == ring[i]).unwrap();
            let b = f.vertices.iter().position(|v| *v == ring[j]).unwrap();
            if (a + 1) % 4 != b && (b + 1) % 4 != a {
                return Err(unsupported(
                    "edited opening rim band edge is not consecutive",
                ));
            }
            for (k, index, other) in [(i, a, b), (j, b, a)] {
                let q = f.vertices[if (index + 1) % 4 == other {
                    (index + 3) % 4
                } else {
                    (index + 1) % 4
                }];
                if next[k].is_some_and(|v| v != q) {
                    return Err(unsupported(
                        "edited opening rim bands need shared corner rails",
                    ));
                }
                next[k] = Some(q);
            }
            layer.push(id);
        }
        let expected_incidence = if visited.is_empty() || opposite.is_some() {
            3
        } else {
            4
        };
        if ring.iter().any(|v| {
            source
                .faces
                .values()
                .filter(|f| f.vertices.contains(v))
                .count()
                != expected_incidence
        }) {
            return Err(unsupported(
                "edited opening rim requires isolated cap and wall-band vertices",
            ));
        }
        if opposite.is_some() {
            if opposite == Some(face) || !layer.is_empty() || !cut {
                return Err(unsupported(
                    "edited opening rim needs straight bore clearance deeper than width",
                ));
            }
            return Ok((walls, bottoms, replace, removed, consumed));
        }
        if visited.len() >= 128 * count {
            return Err(unsupported("edited opening rim exceeds 128 wall bands"));
        }
        if layer.len() != count || layer.iter().collect::<BTreeSet<_>>().len() != count {
            return Err(unsupported("edited opening rim incomplete band"));
        }
        let next = next
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| unsupported("edited opening rim incomplete corner rails"))?;
        let z = -dot(sub(source.vertices[&next[0]], source.vertices[&ids[0]]), n);
        if !z.is_finite()
            || z <= last_z + eps
            || next.iter().enumerate().any(|(i, v)| {
                (-dot(sub(source.vertices[v], source.vertices[&ids[i]]), n) - z).abs() > eps
            })
        {
            return Err(unsupported(
                "edited opening rim bands need parallel planes and monotonic depth",
            ));
        }
        let aligned = next.iter().enumerate().all(|(i, v)| {
            near(
                sub(source.vertices[v], source.vertices[&ids[i]]),
                n.map(|x| -x * z),
                eps,
            )
        });
        if !cut {
            if !straight || !aligned {
                return Err(unsupported(
                    "edited opening rim selected mouth must be untrimmed with perpendicular bore clearance",
                ));
            }
            for i in 0..count {
                consumed[i].push(layer[i]);
            }
            if z > width as f64 + eps {
                for i in 0..count {
                    walls[i] = layer[i];
                    bottoms.insert(ids[i], next[i]);
                    replace.insert(ring[i], i);
                }
                cut = true;
            } else {
                removed.extend(layer.iter().copied());
            }
        }
        straight &= aligned;
        visited.extend(layer.iter().copied());
        previous = layer;
        ring = next;
        last_z = z;
    }
    Err(unsupported("edited opening rim exceeds 128 wall bands"))
}
fn build_impl(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: Profile,
    mode: Mode,
) -> Result<OperationPlan, ModelError> {
    let shaped = !matches!(mode, Mode::Rectangular);
    let edited = matches!(mode, Mode::Edited);
    if !width.is_finite()
        || width <= 0.
        || !(1..=16).contains(&segments)
        || (profile == Profile::Chamfer && segments != 1)
    {
        return Err(invalid(
            "opening rim needs positive width, 1..16 segments; chamfer needs one segment",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported("opening rim source budget 8192 vertices/faces"));
    }
    let cap = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("unknown opening rim cap"))?;
    let mut legacy_frame = None;
    if !shaped {
        if cap.hole_names != [hole]
            || cap.hole_starts != [4]
            || cap.vertices.len() != 8
            || cap.quad_diagonal.is_some()
        {
            return Err(unsupported(
                "opening rim requires rectangular cap with exactly one named rectangular hole",
            ));
        }
        let ids = &cap.vertices[4..];
        let p: Vec<_> = ids.iter().map(|v| source.vertices[v]).collect();
        let a = sub(p[1], p[0]);
        let b = sub(p[3], p[0]);
        let lengths = [dot(a, a).sqrt(), dot(b, b).sqrt()];
        if lengths
            .iter()
            .any(|l| !l.is_finite() || *l <= lengths[0].max(lengths[1]) * 1e-7)
        {
            return Err(unsupported(
                "opening rim rectangle must have two resolved nondegenerate axes",
            ));
        }
        let u = unit(a);
        let v = unit(b);
        let n = cross(v, u);
        let scale = lengths[0].max(lengths[1]).max(width as f64);
        let eps = scale * 1e-6;
        if dot(u, v).abs() > 1e-6 || !near(sub(p[2], p[1]), b, eps) {
            return Err(unsupported("opening rim hole must be rectangular"));
        }
        let outer: Vec<_> = cap.vertices[..4]
            .iter()
            .map(|id| sub(source.vertices[id], p[0]))
            .collect();
        let xy: Vec<_> = outer.iter().map(|q| [dot(*q, u), dot(*q, v)]).collect();
        let lo = [
            xy.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min),
            xy.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min),
        ];
        let hi = [
            xy.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max),
            xy.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max),
        ];
        if outer.iter().any(|q| dot(*q, n).abs() > eps)
            || xy.iter().any(|q| {
                (q[0] - lo[0]).abs().min((q[0] - hi[0]).abs()) > eps
                    || (q[1] - lo[1]).abs().min((q[1] - hi[1]).abs()) > eps
            })
            || lo[0] + width as f64 >= -eps
            || lo[1] + width as f64 >= -eps
            || hi[0] - width as f64 <= lengths[0] + eps
            || hi[1] - width as f64 <= lengths[1] + eps
        {
            return Err(unsupported(
                "opening rim outer rectangle must align and leave strict width clearance",
            ));
        }
        // Preserve the legacy frame, summation order and rectangle construction.
        let miters = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
            .into_iter()
            .map(|signs| std::array::from_fn(|k| signs.0 * u[k] + signs.1 * v[k]))
            .collect();
        legacy_frame = Some((n, miters, eps));
    }
    if cap.quad_diagonal.is_some() || cap.hole_names.len() > 16 || cap.vertices.len() > 1024 {
        return Err(unsupported(
            "opening rim cap needs <=16 named holes, <=1024 corners and no declared quad diagonal",
        ));
    }
    let hole_index = cap
        .hole_names
        .iter()
        .position(|name| name == hole)
        .ok_or_else(|| invalid("unknown named opening rim hole"))?;
    let start = cap.hole_starts[hole_index] as usize;
    let end = cap
        .hole_starts
        .get(hole_index + 1)
        .map(|x| *x as usize)
        .unwrap_or(cap.vertices.len());
    let ids = &cap.vertices[start..end];
    let count = ids.len();
    if !(3..=64).contains(&count) {
        return Err(unsupported(
            "opening rim requires 3..64 sampled polygon corners",
        ));
    }
    let p: Vec<_> = ids.iter().map(|v| source.vertices[v]).collect();
    let (n, miters, eps) = if let Some(frame) = legacy_frame {
        frame
    } else {
        // Local f64 coordinates avoid a translation-dependent normal/offset calculation.
        let outer = &cap.vertices[..cap.hole_starts[0] as usize];
        let origin = source.vertices[&outer[0]];
        let mut normal = [0.; 3];
        for i in 0..outer.len() {
            let c = cross(
                sub(source.vertices[&outer[i]], origin),
                sub(source.vertices[&outer[(i + 1) % outer.len()]], origin),
            );
            for k in 0..3 {
                normal[k] += c[k];
            }
        }
        if !dot(normal, normal).is_finite() || dot(normal, normal) <= 0. {
            return Err(unsupported("opening rim cap has an unresolved normal"));
        }
        let n = unit(normal);
        let u = unit(sub(p[1], p[0]));
        let v = cross(n, u);
        let xy: Vec<[f64; 2]> = p
            .iter()
            .map(|q| {
                let d = sub(*q, p[0]);
                [dot(d, u), dot(d, v)]
            })
            .collect();
        // Bore alignment and corner resolution are local to this opening;
        // a large outer cap must not hide skew or unresolved small port edges.
        let scale = p
            .iter()
            .map(|q| {
                let d = sub(*q, p[0]);
                dot(d, d).sqrt()
            })
            .fold(width as f64, f64::max);
        let eps = scale * 1e-6;
        if cap
            .vertices
            .iter()
            .any(|id| dot(sub(source.vertices[id], origin), n).abs() > eps)
        {
            return Err(unsupported("opening rim requires a planar cap"));
        }
        let mut miters = Vec::with_capacity(count);
        for i in 0..count {
            let a = xy[(i + count - 1) % count];
            let b = xy[i];
            let c = xy[(i + 1) % count];
            let e = [b[0] - a[0], b[1] - a[1]];
            let f = [c[0] - b[0], c[1] - b[1]];
            let el = e[0].hypot(e[1]);
            let fl = f[0].hypot(f[1]);
            let d = (e[0] * f[1] - e[1] * f[0]) / (el * fl);
            if el <= eps || fl <= eps || !d.is_finite() || d.abs() <= 1e-6 {
                return Err(unsupported(
                    "opening rim miter needs resolved noncollinear neighboring edges",
                ));
            }
            // A hole's boundary is clockwise. Left normals point into cap material.
            let a = [-e[1] / el, e[0] / el];
            let b = [-f[1] / fl, f[0] / fl];
            let denominator = 1. + a[0] * b[0] + a[1] * b[1];
            let m = [(a[0] + b[0]) / denominator, (a[1] + b[1]) / denominator];
            if !m.iter().all(|x| x.is_finite()) || m[0].hypot(m[1]) > 64. {
                return Err(unsupported(
                    "opening rim miter exceeds bounded 64x width corner reach",
                ));
            }
            miters.push(std::array::from_fn::<_, 3, _>(|k| {
                m[0] * u[k] + m[1] * v[k]
            }));
        }
        // No edge may disappear or reverse at the maximum offset. Face validation
        // below also checks offset self-intersection and all neighboring openings.
        for i in 0..count {
            let j = (i + 1) % count;
            let e = sub(p[j], p[i]);
            let shifted: [f64; 3] =
                std::array::from_fn(|k| e[k] + width as f64 * (miters[j][k] - miters[i][k]));
            if dot(e, shifted) <= eps * dot(e, e).sqrt() {
                return Err(unsupported(
                    "opening rim offset collapses or reverses a polygon edge",
                ));
            }
        }
        (n, miters, eps)
    };
    let (_walls, bottoms, replacements, removed, consumed) = if edited {
        edited_bands(source, face, hole, ids, n, width, eps)?
    } else {
        let mut walls = vec![];
        let mut bottoms = BTreeMap::new();
        let mut depth = None;
        for i in 0..count {
            let j = (i + 1) % count;
            let adjacent = source
                .faces
                .iter()
                .filter(|(id, f)| {
                    **id != face
                        && f.boundary_corner_pairs().is_ok_and(|pairs| {
                            pairs.iter().any(|&(a, b)| {
                                key([f.vertices[a], f.vertices[b]]) == key([ids[i], ids[j]])
                            })
                        })
                })
                .collect::<Vec<_>>();
            if adjacent.len() != 1 {
                return Err(unsupported(
                    "opening rim requires closed cap/bore adjacency",
                ));
            }
            let (&id, f) = adjacent[0];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
                return Err(unsupported(
                    "opening rim bore walls must be full planar rectangles",
                ));
            }
            let mut found = vec![];
            for k in [i, j] {
                let candidate = f
                    .vertices
                    .iter()
                    .filter(|q| !ids.contains(q))
                    .filter_map(|q| {
                        let d = sub(source.vertices[q], p[k]);
                        let z = -dot(d, n);
                        (z > width as f64 + eps && near(d, n.map(|x| -x * z), eps))
                            .then_some((*q, z))
                    })
                    .collect::<Vec<_>>();
                if candidate.len() != 1 {
                    return Err(unsupported(
                        "opening rim needs perpendicular bore walls deeper than width",
                    ));
                }
                let (q, z) = candidate[0];
                if depth.is_some_and(|d: f64| (d - z).abs() > eps) {
                    return Err(unsupported("opening rim bore depth must be uniform"));
                }
                depth = Some(z);
                bottoms.insert(ids[k], q);
                found.push(q);
            }
            if found[0] == found[1] {
                return Err(unsupported("collapsed opening rim wall"));
            }
            walls.push(id);
        }
        if walls.iter().collect::<BTreeSet<_>>().len() != count
            || bottoms.len() != count
            || ids.iter().any(|v| {
                source
                    .faces
                    .values()
                    .filter(|f| f.vertices.contains(v))
                    .count()
                    != 3
            })
        {
            return Err(unsupported(
                "opening rim requires an isolated prismatic aperture neighborhood",
            ));
        }
        // The far mouth must remain a genuine cap boundary, not an uncapped sheet.
        let opposite = source
            .faces
            .iter()
            .filter(|(id, f)| {
                **id != face
                    && (shaped || f.hole_names == [hole])
                    && f.hole_names.iter().any(|name| name == hole)
                    && f.rings().is_ok_and(|rs| {
                        rs.iter().skip(1).enumerate().any(|(i, r)| {
                            f.hole_names[i] == hole
                                && r.len() == count
                                && r.iter().all(|v| bottoms.values().any(|q| q == v))
                        })
                    })
            })
            .count();
        if opposite != 1 {
            return Err(unsupported(
                "opening rim needs an opposite cap with the same named prismatic bore",
            ));
        }
        (
            walls.clone(),
            bottoms,
            ids.iter().enumerate().map(|(i, v)| (*v, i)).collect(),
            BTreeSet::new(),
            walls.iter().map(|id| vec![*id]).collect::<Vec<_>>(),
        )
    };
    // Other disconnected assets may be open, but the housing component is closed.
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &source.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(id);
        }
    }
    let mut component = BTreeSet::new();
    let mut pending = vec![face];
    while let Some(id) = pending.pop() {
        if !component.insert(id) {
            continue;
        }
        let f = &source.faces[&id];
        for (a, b) in f.boundary_corner_pairs()? {
            let adjacent = &incidence[&key([f.vertices[a], f.vertices[b]])];
            if adjacent.len() != 2 {
                return Err(unsupported("opening rim housing component must be closed"));
            }
            pending.extend(
                adjacent
                    .iter()
                    .copied()
                    .filter(|other| !component.contains(other)),
            );
        }
    }
    let touched = std::iter::once(face)
        .chain(consumed.iter().flatten().copied())
        .collect::<BTreeSet<_>>();
    for present in [
        touched
            .iter()
            .filter(|id| source.game_attributes.uv1.contains_key(id))
            .count(),
        touched
            .iter()
            .filter(|id| source.game_attributes.colors.contains_key(id))
            .count(),
    ] {
        if present != 0 && present != touched.len() {
            return Err(unsupported(
                "opening rim optional channels must cover all touched source charts or none",
            ));
        }
    }
    if source.edges.values().any(|e| {
        e.crease > 0.
            && e.vertices
                .iter()
                .any(|v| ids.contains(v) || replacements.contains_key(v))
            || (edited
                && e.crease > 0.
                && removed.iter().any(|id| {
                    source.faces[id]
                        .vertices
                        .iter()
                        .any(|v| e.vertices.contains(v))
                }))
    }) {
        return Err(unsupported(
            "opening rim cannot trim protected crease edges",
        ));
    }
    let mut mesh = source.clone();
    let mut rings = vec![];
    for s in 0..=segments {
        let t = s as f64 / segments as f64;
        let theta = t * std::f64::consts::FRAC_PI_2;
        let (offset, z) = if profile == Profile::Round {
            (
                width as f64 * (1. - theta.sin()),
                width as f64 * (1. - theta.cos()),
            )
        } else {
            (width as f64 * (1. - t), width as f64 * t)
        };
        let mut ring = vec![];
        for (i, point) in p.iter().enumerate() {
            let exact: [f64; 3] =
                std::array::from_fn(|k| point[k] as f64 + offset * miters[i][k] - z * n[k]);
            let q = exact.map(|x| x as f32);
            if (0..3)
                .any(|k| !q[k].is_finite() || (q[k] as f64 - exact[k]).abs() > width as f64 * 1e-5)
            {
                return Err(unsupported(
                    "opening rim f32 rounding exceeds 1e-5 of width; use local coordinates or a larger width",
                ));
            }
            ring.push(add_vertex(&mut mesh, q)?);
        }
        rings.push(ring);
    }
    let mut provenance = source
        .faces
        .keys()
        .map(|&f| (f, vec![f]))
        .collect::<BTreeMap<_, _>>();
    for &id in &removed {
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
        provenance.remove(&id);
    }
    for &id in touched.iter().filter(|id| !removed.contains(id)) {
        let sf = &source.faces[&id];
        let mut f = sf.clone();
        let mut ws = vec![];
        for (k, v) in f.vertices.iter_mut().enumerate() {
            if let Some(i) = if id == face {
                ids.iter().position(|q| q == v)
            } else {
                replacements.get(v).copied()
            } {
                *v = if id == face {
                    rings[0][i]
                } else {
                    rings[segments as usize][i]
                };
                ws.push(weights(source, sf, mesh.vertices[v], 1e-6)?);
            } else {
                ws.push(vec![(k, 1.)]);
            }
        }
        f.corner_uvs = ws
            .iter()
            .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
            .collect();
        mesh.faces.insert(id, f);
        attribute_transfer::corners(source, &mut mesh, id, id, &ws);
        if shaped && let Some(colors) = source.game_attributes.colors.get(&id) {
            // Barycentric containment permits tiny negative roundoff at triangle
            // boundaries. Convex f64 color interpolation keeps legal endpoint
            // channels (notably alpha=1) legal without changing legacy arithmetic.
            let transferred = ws
                .iter()
                .map(|weights| {
                    let sum: f64 = weights.iter().map(|(_, w)| f64::from(*w).max(0.)).sum();
                    std::array::from_fn(|k| {
                        let lo = weights
                            .iter()
                            .map(|(i, _)| colors[*i][k])
                            .fold(f32::INFINITY, f32::min);
                        let hi = weights
                            .iter()
                            .map(|(i, _)| colors[*i][k])
                            .fold(f32::NEG_INFINITY, f32::max);
                        let value = weights
                            .iter()
                            .map(|(i, w)| f64::from(colors[*i][k]) * f64::from(*w).max(0.))
                            .sum::<f64>()
                            / sum;
                        (value as f32).clamp(lo, hi)
                    })
                })
                .collect();
            mesh.game_attributes.colors.insert(id, transferred);
        }
    }
    let mut rim = vec![];
    let mut distance = 0.;
    for i in 0..count {
        let j = (i + 1) % count;
        let length = dot(sub(p[j], p[i]), sub(p[j], p[i])).sqrt() as f32;
        for s in 0..segments as usize {
            let arc = if profile == Profile::Round {
                width * std::f32::consts::FRAC_PI_2
            } else {
                width * 2f32.sqrt()
            };
            let uv = vec![
                [distance + length, arc * s as f32 / segments as f32],
                [distance, arc * s as f32 / segments as f32],
                [distance, arc * (s + 1) as f32 / segments as f32],
                [distance + length, arc * (s + 1) as f32 / segments as f32],
            ];
            let id = add_face(
                &mut mesh,
                vec![rings[s][j], rings[s][i], rings[s + 1][i], rings[s + 1][j]],
                uv.clone(),
                cap.material,
            )?;
            mesh.faces.get_mut(&id).unwrap().shading = cap.shading;
            if source.game_attributes.uv1.contains_key(&face) {
                mesh.game_attributes.uv1.insert(id, uv);
            }
            if let Some(c) = source.game_attributes.colors.get(&face) {
                mesh.game_attributes.colors.insert(
                    id,
                    vec![c[start + j], c[start + i], c[start + i], c[start + j]],
                );
            }
            let mut origins = vec![face];
            origins.extend(consumed[i].iter().copied());
            provenance.insert(id, origins);
            rim.push(id);
        }
        distance += length;
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    // Existing bore-edge seam policy follows the shortened descendant.
    for old in source.edges.values() {
        let mut pair = old.vertices;
        let mut changed = false;
        for v in &mut pair {
            if let Some(i) = replacements.get(v).copied() {
                *v = rings[segments as usize][i];
                changed = true;
            }
        }
        if changed
            && old
                .vertices
                .iter()
                .any(|v| bottoms.values().any(|q| q == v))
            && let Some(edge) = mesh
                .edges
                .values_mut()
                .find(|e| key(e.vertices) == key(pair))
        {
            edge.seam = old.seam;
            edge.crease = old.crease;
        }
    }
    let rim_vertices = rings.iter().flatten().copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if e.vertices.iter().all(|v| rim_vertices.contains(v)) {
            e.seam = true;
        }
    }
    let modified = touched
        .into_iter()
        .filter(|id| !removed.contains(id))
        .collect::<Vec<_>>();
    let mut all = modified.clone();
    all.extend(&rim);
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("modified_faces".into(), modified),
            ("rim_faces".into(), rim),
        ]),
        provenance,
    )
}
