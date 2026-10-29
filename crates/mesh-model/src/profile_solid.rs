//! Correspondence-preserving physical miter lofts of bounded XY profiles.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileStation {
    pub height: f64,
    pub offset: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileExtrudeDraftParams {
    pub height: f64,
    pub top_offset: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileExtrudeSteppedParams {
    pub stations: Vec<ProfileStation>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHollowParams {
    pub wall: f64,
    pub floor: f64,
    pub stations: Vec<ProfileStation>,
}
type Roles = BTreeMap<String, Vec<FaceId>>;
type P = [f64; 2];
// Track actual triangle altitudes, rather than only parameter magnitudes. A steep
// draft or narrow ledge can have a much smaller feature than either input.
fn join_scale(
    a: &[Vec<P>],
    ah: f64,
    b: &[Vec<P>],
    bh: f64,
    scale: &mut f64,
) -> Result<(), ModelError> {
    for (ar, br) in a.iter().zip(b) {
        for i in 0..ar.len() {
            let j = (i + 1) % ar.len();
            let points = [
                [ar[i][0], ar[i][1], ah],
                [ar[j][0], ar[j][1], ah],
                [br[j][0], br[j][1], bh],
                [br[i][0], br[i][1], bh],
            ];
            for indices in [[0, 1, 2], [0, 2, 3]] {
                let [p, q, r] = indices.map(|k| points[k]);
                let u: [f64; 3] = std::array::from_fn(|k| q[k] - p[k]);
                let v: [f64; 3] = std::array::from_fn(|k| r[k] - p[k]);
                let normal = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let twice_area = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
                for (x, y) in [(p, q), (q, r), (r, p)] {
                    let edge = (0..3).map(|k| (x[k] - y[k]).powi(2)).sum::<f64>().sqrt();
                    *scale = scale.min(twice_area / edge);
                }
            }
        }
    }
    if !scale.is_finite() || *scale <= 0. {
        return Err(unsupported(
            "profile solid has a collapsed generated triangle",
        ));
    }
    Ok(())
}
fn boundary_clearance(a: &[Vec<P>], b: &[Vec<P>], scale: &mut f64) -> Result<(), ModelError> {
    for ar in a {
        for br in b {
            for i in 0..ar.len() {
                for j in 0..br.len() {
                    let p = ar[i];
                    let q = ar[(i + 1) % ar.len()];
                    let r = br[j];
                    let t = br[(j + 1) % br.len()];
                    let side = [
                        cross(sub(q, p), sub(r, p)),
                        cross(sub(q, p), sub(t, p)),
                        cross(sub(t, r), sub(p, r)),
                        cross(sub(t, r), sub(q, r)),
                    ];
                    if side[0] * side[1] <= 0.
                        && side[2] * side[3] <= 0.
                        && p[0].min(q[0]) <= r[0].max(t[0])
                        && r[0].min(t[0]) <= p[0].max(q[0])
                        && p[1].min(q[1]) <= r[1].max(t[1])
                        && r[1].min(t[1]) <= p[1].max(q[1])
                    {
                        return Err(unsupported("hollow boundaries contact or cross"));
                    }
                    for d in [
                        distance(p, r, t),
                        distance(q, r, t),
                        distance(r, p, q),
                        distance(t, p, q),
                    ] {
                        *scale = scale.min(d);
                    }
                }
            }
        }
    }
    Ok(())
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn area(r: &[P]) -> f64 {
    (0..r.len())
        .map(|i| cross(sub(r[i], r[0]), sub(r[(i + 1) % r.len()], r[0])))
        .sum()
}
fn distance(p: P, a: P, b: P) -> f64 {
    let e = sub(b, a);
    let q = sub(p, a);
    let t = (dot(q, e) / dot(e, e)).clamp(0., 1.);
    (q[0] - t * e[0]).hypot(q[1] - t * e[1])
}
fn inside(p: P, r: &[P]) -> bool {
    let mut yes = false;
    for i in 0..r.len() {
        let a = r[i];
        let b = r[(i + 1) % r.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            yes = !yes;
        }
    }
    yes
}
fn validate(rings: &[Vec<P>], scale: &mut f64) -> Result<(), ModelError> {
    for (k, r) in rings.iter().enumerate() {
        if !area(r).is_finite() || if k == 0 { area(r) <= 0. } else { area(r) >= 0. } {
            return Err(unsupported("profile offset reverses boundary orientation"));
        }
        for i in 0..r.len() {
            let a = r[i];
            let b = r[(i + 1) % r.len()];
            *scale = scale.min(sub(b, a)[0].hypot(sub(b, a)[1]));
            for (l, s) in rings.iter().enumerate().skip(k) {
                for j in 0..s.len() {
                    if k == l && (j <= i || j == (i + 1) % r.len() || (j + 1) % r.len() == i) {
                        continue;
                    }
                    let c = s[j];
                    let d = s[(j + 1) % s.len()];
                    let x = cross(sub(b, a), sub(c, a));
                    let y = cross(sub(b, a), sub(d, a));
                    let z = cross(sub(d, c), sub(a, c));
                    let w = cross(sub(d, c), sub(b, c));
                    if x * y <= 0.
                        && z * w <= 0.
                        && a[0].min(b[0]) <= c[0].max(d[0])
                        && c[0].min(d[0]) <= a[0].max(b[0])
                        && a[1].min(b[1]) <= c[1].max(d[1])
                        && c[1].min(d[1]) <= a[1].max(b[1])
                    {
                        return Err(unsupported("profile boundaries cross or contact"));
                    }
                    for v in [
                        distance(a, c, d),
                        distance(b, c, d),
                        distance(c, a, b),
                        distance(d, a, b),
                    ] {
                        *scale = scale.min(v);
                    }
                }
            }
        }
        if k > 0
            && (!inside(r[0], &rings[0])
                || (1..k).any(|j| inside(r[0], &rings[j]) || inside(rings[j][0], r)))
        {
            return Err(unsupported("profile hole ownership changes"));
        }
    }
    if !scale.is_finite() || *scale <= 0. {
        return Err(unsupported("profile has collapsed feature"));
    }
    Ok(())
}
fn offset(rings: &[Vec<P>], d: f64, scale: &mut f64) -> Result<Vec<Vec<P>>, ModelError> {
    let mut out = vec![];
    for r in rings {
        let n = r.len();
        let mut q = vec![];
        for i in 0..n {
            let a = sub(r[i], r[(i + n - 1) % n]);
            let b = sub(r[(i + 1) % n], r[i]);
            let al = a[0].hypot(a[1]);
            let bl = b[0].hypot(b[1]);
            let a = [a[1] / al, -a[0] / al];
            let b = [b[1] / bl, -b[0] / bl];
            let det = cross(a, b);
            if det.abs() < 1e-8 {
                return Err(unsupported(
                    "profile miter corner is collinear or near parallel",
                ));
            }
            let v = [(b[1] - a[1]) / det, (a[0] - b[0]) / det];
            if v[0].hypot(v[1]) > 1000. {
                return Err(unsupported("profile miter ratio exceeds 1000"));
            }
            q.push([r[i][0] + d * v[0], r[i][1] + d * v[1]]);
        }
        for i in 0..n {
            if dot(sub(r[(i + 1) % n], r[i]), sub(q[(i + 1) % n], q[i])) <= 0. {
                return Err(unsupported("profile offset edge collapses or reverses"));
            }
        }
        out.push(q);
    }
    validate(&out, scale)?;
    Ok(out)
}
fn stations(s: &[ProfileStation]) -> Result<(), ModelError> {
    if !(2..=16).contains(&s.len())
        || s[0].height != 0.
        || s[0].offset != 0.
        || s.last().unwrap().height <= 0.
        || s.iter().any(|p| {
            !p.height.is_finite()
                || !p.offset.is_finite()
                || p.height < 0.
                || p.height > 1e6
                || p.offset.abs() > 1e6
        })
        || s.windows(2)
            .any(|p| p[0].height > p[1].height || p[0] == p[1])
    {
        return Err(invalid(
            "profile requires 2..16 finite distinct nondecreasing stations beginning (0,0), positive final height, magnitudes <=1e6",
        ));
    }
    Ok(())
}
pub(crate) struct ProfileSolidLayout {
    pub(crate) outer: Vec<Vec<Vec<P>>>,
    pub(crate) cavity: Vec<Vec<Vec<P>>>,
    pub(crate) cavity_s: Vec<ProfileStation>,
    pub(crate) scale: f64,
}
pub(crate) fn layout(
    rings: &[Vec<P>],
    s: &[ProfileStation],
    hollow: Option<(f64, f64)>,
) -> Result<ProfileSolidLayout, ModelError> {
    stations(s)?;
    if s[1].height == 0. {
        return Err(unsupported(
            "profile solids require the first station interval to have positive height",
        ));
    }
    let mut scale = f64::INFINITY;
    validate(rings, &mut scale)?;
    for p in s {
        if p.offset != 0. {
            scale = scale.min(p.offset.abs());
        }
    }
    for p in s.windows(2) {
        let dh = p[1].height - p[0].height;
        let dd = (p[1].offset - p[0].offset).abs();
        if dh > 0. {
            scale = scale.min(dh);
        }
        if dd > 0. {
            scale = scale.min(dd);
        }
    }
    let outer = s
        .iter()
        .map(|p| offset(rings, p.offset, &mut scale))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cavity_s = vec![];
    let mut cavity = vec![];
    if let Some((wall, floor)) = hollow {
        let first = s.iter().find(|p| p.height > 0.).unwrap();
        if !wall.is_finite()
            || wall <= 0.
            || wall > 1e6
            || !floor.is_finite()
            || floor < 0.
            || floor >= first.height
        {
            return Err(invalid(
                "hollow requires positive finite wall <=1e6 and 0 <= floor < first positive station height",
            ));
        }
        scale = scale.min(wall);
        if floor > 0. {
            scale = scale.min(floor).min(first.height - floor);
            let i = s.iter().position(|p| p.height > 0.).unwrap();
            let a = &s[i - 1];
            let b = &s[i];
            cavity_s.push(ProfileStation {
                height: floor,
                offset: a.offset
                    + (b.offset - a.offset) * (floor - a.height) / (b.height - a.height),
            });
            cavity_s.extend_from_slice(&s[i..]);
        } else {
            cavity_s = s.to_vec();
        }
        for pair in s.windows(2) {
            if pair[0].height == pair[1].height {
                let delta = (pair[1].offset - pair[0].offset).abs();
                if delta >= wall {
                    return Err(unsupported(
                        "same-height hollow ledge must be narrower than wall",
                    ));
                }
                // The two wall bands must retain a representable material overlap.
                // Audit both cross-station boundaries, including concave corners.
                scale = scale.min(wall - delta);
                let before_outer = offset(rings, pair[0].offset, &mut scale)?;
                let after_outer = offset(rings, pair[1].offset, &mut scale)?;
                let before_inner = offset(rings, pair[0].offset - wall, &mut scale)?;
                let after_inner = offset(rings, pair[1].offset - wall, &mut scale)?;
                boundary_clearance(&before_outer, &after_inner, &mut scale)?;
                boundary_clearance(&after_outer, &before_inner, &mut scale)?;
            }
        }
        for p in &cavity_s {
            cavity.push(offset(rings, p.offset - wall, &mut scale)?);
        }
        for (r, p) in cavity.iter().zip(&cavity_s) {
            let outside = offset(rings, p.offset, &mut scale)?;
            boundary_clearance(&outside, r, &mut scale)?;
        }
        for pair in cavity_s.windows(2) {
            let delta = (pair[1].offset - pair[0].offset).abs();
            if delta > 0. {
                scale = scale.min(delta);
            }
        }
        for i in 1..cavity.len() {
            join_scale(
                &cavity[i - 1],
                cavity_s[i - 1].height,
                &cavity[i],
                cavity_s[i].height,
                &mut scale,
            )?;
        }
        join_scale(
            outer.last().unwrap(),
            s.last().unwrap().height,
            cavity.last().unwrap(),
            s.last().unwrap().height,
            &mut scale,
        )?;
        if floor == 0. {
            join_scale(&outer[0], 0., &cavity[0], 0., &mut scale)?;
        }
    }
    for i in 1..outer.len() {
        join_scale(
            &outer[i - 1],
            s[i - 1].height,
            &outer[i],
            s[i].height,
            &mut scale,
        )?;
    }
    // Coordinate range and conversion use the smallest generated feature, including
    // cavity-floor spacing, wall clearance and sloped triangle altitudes.
    if outer
        .iter()
        .chain(cavity.iter())
        .flatten()
        .flatten()
        .flatten()
        .any(|x| x.abs() > scale * 1e8)
        || s.last().unwrap().height > scale * 1e8
    {
        return Err(unsupported(
            "profile solid exceeds feature-relative coordinate range 1e8",
        ));
    }
    Ok(ProfileSolidLayout {
        outer,
        cavity,
        cavity_s,
        scale,
    })
}
struct Builder<'a> {
    source: &'a PolyMesh,
    out: &'a mut PolyMesh,
    face: FaceId,
    recipes: &'a mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &'a mut BTreeMap<FaceId, Vec<FaceId>>,
    roles: Roles,
    scale: f64,
    starts: Vec<usize>,
    names: Vec<String>,
}
impl Builder<'_> {
    fn row(&mut self, rings: &[Vec<P>], h: f64) -> Result<Vec<VertexId>, ModelError> {
        let mut ids = vec![];
        for p in rings.iter().flatten() {
            let target = [p[0], p[1], h];
            let q = target.map(|x| x as f32);
            if target
                .iter()
                .zip(q)
                .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > self.scale * 2e-6)
            {
                return Err(unsupported(
                    "profile solid exceeds local feature-relative f32 precision",
                ));
            }
            let id = add_vertex(self.out, [0.; 3])?;
            self.recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![],
                    matrix: IDENTITY,
                    offset: q,
                },
            );
            ids.push(id);
        }
        Ok(ids)
    }
    fn face(
        &mut self,
        corners: Vec<(VertexId, usize)>,
        holes: bool,
        roles: &[String],
    ) -> Result<FaceId, ModelError> {
        let sf = &self.source.faces[&self.face];
        let uv = if holes {
            corners
                .iter()
                .map(|(v, _)| {
                    let p = self.recipes[v].offset;
                    [p[0], p[1]]
                })
                .collect::<Vec<_>>()
        } else {
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        };
        let id = add_face(
            self.out,
            corners.iter().map(|p| p.0).collect(),
            uv.clone(),
            sf.material,
        )?;
        let f = self.out.faces.get_mut(&id).unwrap();
        f.shading = sf.shading;
        if holes {
            f.hole_starts = self.starts.iter().skip(1).map(|s| *s as u32).collect();
            f.hole_names = self.names.clone();
        }
        if let Some(colors) = self.source.game_attributes.colors.get(&self.face) {
            self.out
                .game_attributes
                .colors
                .insert(id, corners.iter().map(|p| colors[p.1]).collect());
        }
        if self.source.game_attributes.uv1.contains_key(&self.face) {
            self.out.game_attributes.uv1.insert(id, uv);
        }
        self.provenance.insert(id, vec![self.face]);
        self.roles.entry("faces".into()).or_default().push(id);
        for role in roles {
            self.roles.entry(role.clone()).or_default().push(id);
        }
        Ok(id)
    }
    fn cap(&mut self, row: &[VertexId], reverse: bool, role: &str) -> Result<(), ModelError> {
        let mut c = vec![];
        for k in 0..self.starts.len() {
            let end = self.starts.get(k + 1).copied().unwrap_or(row.len());
            let mut ring = (self.starts[k]..end)
                .map(|i| (row[i], i))
                .collect::<Vec<_>>();
            if reverse {
                ring.reverse();
            }
            c.extend(ring);
        }
        self.face(c, true, &[role.into()])?;
        Ok(())
    }
    fn join(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        reverse: bool,
        inner: bool,
        station: usize,
    ) -> Result<(), ModelError> {
        for k in 0..self.starts.len() {
            let start = self.starts[k];
            let end = self.starts.get(k + 1).copied().unwrap_or(a.len());
            for i in start..end {
                let j = if i + 1 == end { start } else { i + 1 };
                let mut c = vec![(a[i], i), (a[j], j), (b[j], j), (b[i], i)];
                if reverse {
                    c.reverse();
                }
                let mut roles = vec![format!("station_{station}")];
                if inner {
                    roles.push("inner_walls".into());
                } else if k == 0 {
                    roles.push("outer_walls".into());
                } else {
                    roles.push("hole_walls".into());
                    roles.push(format!("hole_walls.{}", self.names[k - 1]));
                }
                let id = self.face(c, false, &roles)?;
                // Reversing four corners swaps the index names of the same physical
                // diagonal. Keep the split whose f64 altitudes join_scale audited.
                self.out.faces.get_mut(&id).unwrap().quad_diagonal = Some(if reverse {
                    QuadDiagonal::OneThree
                } else {
                    QuadDiagonal::ZeroTwo
                });
            }
        }
        Ok(())
    }
}
fn build(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    s: &[ProfileStation],
    hollow: Option<(f64, f64)>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<Roles, ModelError> {
    stations(s)?;
    if s[1].height == 0. {
        return Err(unsupported(
            "profile solids require the first station interval to have positive height",
        ));
    }
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing profile face"))?;
    let ranges = sf.ring_ranges()?;
    if sf.quad_diagonal.is_some()
        || sf.vertices.len() > 64
        || ranges.len() > 17
        || sf.vertices.iter().any(|v| source.vertices[v][2] != 0.)
        || source
            .faces
            .iter()
            .any(|(id, f)| *id != face && f.vertices.iter().any(|v| sf.vertices.contains(v)))
        || source
            .edges
            .values()
            .any(|e| e.crease != 0. && e.vertices.iter().any(|v| sf.vertices.contains(v)))
    {
        return Err(unsupported(
            "profile solid requires isolated ordinary XY z=0 profile, <=64 corners, <=16 holes, no protected creases",
        ));
    }
    let rings = ranges
        .iter()
        .map(|r| {
            r.clone()
                .map(|i| {
                    let p = source.vertices[&sf.vertices[i]];
                    [f64::from(p[0]), f64::from(p[1])]
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let ProfileSolidLayout {
        outer,
        cavity,
        cavity_s,
        scale,
    } = layout(&rings, s, hollow)?;
    let mut b = Builder {
        source,
        out,
        face,
        recipes,
        provenance,
        roles: [
            "faces",
            "top",
            "bottom",
            "outer_walls",
            "hole_walls",
            "inner_walls",
            "rim",
            "floor",
        ]
        .into_iter()
        .map(|name| (name.into(), vec![]))
        .collect(),
        scale,
        starts: ranges.iter().map(|r| r.start).collect(),
        names: sf.hole_names.clone(),
    };
    let rows = outer
        .iter()
        .zip(s)
        .map(|(r, p)| b.row(r, p.height))
        .collect::<Result<Vec<_>, _>>()?;
    b.out.faces.remove(&face);
    b.out.game_attributes.colors.remove(&face);
    b.out.game_attributes.uv1.remove(&face);
    for v in &sf.vertices {
        b.out.vertices.remove(v);
        b.recipes.remove(v);
    }
    for i in 1..rows.len() {
        b.join(&rows[i - 1], &rows[i], false, false, i)?;
    }
    if let Some((_, floor)) = hollow {
        let inner = cavity
            .iter()
            .zip(&cavity_s)
            .map(|(r, p)| b.row(r, p.height))
            .collect::<Result<Vec<_>, _>>()?;
        for i in 1..inner.len() {
            b.join(&inner[i - 1], &inner[i], true, true, i)?;
        }
        if floor > 0. {
            b.cap(&rows[0], true, "bottom")?;
            b.cap(&inner[0], false, "floor")?;
        } else {
            let before = b.roles.get("faces").map_or(0, Vec::len);
            b.join(&rows[0], &inner[0], true, true, 0)?;
            let ids = b.roles["faces"][before..].to_vec();
            b.roles
                .get_mut("inner_walls")
                .unwrap()
                .retain(|id| !ids.contains(id));
            b.roles.insert("bottom".into(), ids);
        }
        let before = b.roles.get("faces").map_or(0, Vec::len);
        b.join(
            rows.last().unwrap(),
            inner.last().unwrap(),
            false,
            true,
            s.len() - 1,
        )?;
        let rim = b.roles["faces"][before..].to_vec();
        b.roles
            .get_mut("inner_walls")
            .unwrap()
            .retain(|id| !rim.contains(id));
        b.roles.insert("rim".into(), rim);
    } else {
        b.cap(&rows[0], true, "bottom")?;
        b.cap(rows.last().unwrap(), false, "top")?;
    }
    Ok(b.roles)
}
pub(crate) fn draft(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    p: &ProfileExtrudeDraftParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<Roles, ModelError> {
    build(
        source,
        out,
        face,
        &[
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: p.height,
                offset: p.top_offset,
            },
        ],
        None,
        recipes,
        provenance,
    )
}
pub(crate) fn stepped(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    p: &ProfileExtrudeSteppedParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<Roles, ModelError> {
    build(source, out, face, &p.stations, None, recipes, provenance)
}
pub(crate) fn hollow(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    p: &ProfileHollowParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<Roles, ModelError> {
    build(
        source,
        out,
        face,
        &p.stations,
        Some((p.wall, p.floor)),
        recipes,
        provenance,
    )
}
