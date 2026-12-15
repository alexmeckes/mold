//! Bounded exact binary64 halfspace and convex-prism cuts. Rational predicates and
//! intersections run on the host; the executor transports immutable f64 targets.
use super::*;
use num_rational::BigRational as R;
use num_traits::{Signed, ToPrimitive, Zero};

pub const MAX_SOURCE_FACES: usize = 2048;
pub const MAX_SOURCE_TRIANGLES: usize = 2048;
const MAX_POLYGONS: usize = 8192;
const MAX_CORNERS: usize = 32768;
const MAX_WORK: usize = 4_000_000;
type Point = [R; 3];
mod ordinary_cap;
mod triangulation;
pub(super) mod union;
pub use union::{
    MAX_UNION_OPERAND_FACES, MAX_UNION_OPERAND_TRIANGLES, UnionPlacementCheck, plan_union,
};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrimParams {
    pub plane: Plane,
    pub keep: crate::boolean::CutSide,
    pub cap: bool,
    #[serde(default)]
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BisectParams {
    pub plane: Plane,
    pub cap: bool,
    #[serde(default)]
    pub material: u32,
    pub separation: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileCutParams {
    pub profile: Vec<[f64; 3]>,
    pub direction: [f64; 3],
    pub depth: f64,
    #[serde(default)]
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionFrame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub normal: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionRegion {
    pub outer: Vec<[f64; 3]>,
    pub holes: Vec<Vec<[f64; 3]>>,
    pub profile: profile_solid::ProfileSource,
    pub source_faces: Vec<FaceId>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionReport {
    pub frame: SectionFrame,
    pub regions: Vec<SectionRegion>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CutOperation {
    Trim {
        params: TrimParams,
    },
    /// Internal ordinary publication only; never a precise/native wire variant.
    #[serde(skip)]
    #[schemars(skip)]
    OrdinaryTrimConditioned {
        params: TrimParams,
        max_rounding_error: f64,
        protected_feature: f64,
    },
    Bisect {
        params: BisectParams,
    },
    Profile {
        params: ProfileCutParams,
    },
}
/// Recompute the bounded construction from the immutable source at publication;
/// neither a changed coordinate nor a self-consistent forged target list suffices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutPlacementCheck {
    pub source: Box<PreciseMeshV1>,
    pub faces: Vec<FaceId>,
    pub operation: CutOperation,
}
#[derive(Clone)]
struct Corner {
    p: Point,
    uv: [R; 2],
    color: Option<[R; 4]>,
    uv1: Option<[R; 2]>,
}
#[derive(Clone)]
struct Polygon {
    corners: Vec<Corner>,
    /// Immutable represented source triangle, distinct within one parent quad.
    source_triangle: Option<usize>,
    parent: Option<FaceId>,
    material: u32,
    shading: FaceShading,
    original: bool,
}
#[derive(Clone)]
struct ExactPlane {
    n: Point,
    w: R,
}
#[derive(Default)]
struct Budget(usize);
impl Budget {
    fn tick(&mut self) -> Result<(), ModelError> {
        self.0 += 1;
        if self.0 > MAX_WORK {
            Err(unsupported("precise cut exact work budget exceeded"))
        } else {
            Ok(())
        }
    }
}
fn r(v: f64) -> R {
    R::from_float(v).expect("validated finite binary64")
}
fn point(p: [f64; 3]) -> Point {
    p.map(r)
}
fn rd(v: &R) -> Result<f64, ModelError> {
    v.to_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| unsupported("precise cut rational output outside binary64"))
}
fn fp(p: &Point) -> Result<[f64; 3], ModelError> {
    Ok([rd(&p[0])?, rd(&p[1])?, rd(&p[2])?])
}
fn esub(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|k| &a[k] - &b[k])
}
fn edot(a: &Point, b: &Point) -> R {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
fn ecross(a: &Point, b: &Point) -> Point {
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}
impl ExactPlane {
    fn new(p: &Plane) -> Result<Self, ModelError> {
        if p.origin.iter().chain(&p.normal).any(|v| !v.is_finite()) || p.normal == [0.; 3] {
            return Err(invalid(
                "precise cut requires a finite plane and nonzero normal",
            ));
        }
        let n = point(p.normal);
        let w = edot(&n, &point(p.origin));
        Ok(Self { n, w })
    }
    fn at(&self, p: &Point) -> R {
        edot(&self.n, p) - &self.w
    }
    fn flip(&self) -> Self {
        Self {
            n: self.n.clone().map(|v| -v),
            w: -&self.w,
        }
    }
}
fn lerp<const N: usize>(a: &[R; N], b: &[R; N], t: &R) -> [R; N] {
    std::array::from_fn(|k| &a[k] + t * (&b[k] - &a[k]))
}
fn interpolate(a: &Corner, b: &Corner, t: &R) -> Result<Corner, ModelError> {
    let c = Corner {
        p: lerp(&a.p, &b.p, t),
        uv: lerp(&a.uv, &b.uv, t),
        color: a
            .color
            .as_ref()
            .zip(b.color.as_ref())
            .map(|(a, b)| lerp(a, b, t)),
        uv1: a
            .uv1
            .as_ref()
            .zip(b.uv1.as_ref())
            .map(|(a, b)| lerp(a, b, t)),
    };
    if c.p
        .iter()
        .chain(&c.uv)
        .chain(c.color.iter().flatten())
        .chain(c.uv1.iter().flatten())
        .any(|v| v.numer().bits() > 4096 || v.denom().bits() > 4096)
    {
        return Err(unsupported("precise cut rational bit budget exceeded"));
    }
    Ok(c)
}
fn split(
    p: Polygon,
    plane: &ExactPlane,
    budget: &mut Budget,
) -> Result<(Option<Polygon>, Option<Polygon>), ModelError> {
    budget.tick()?;
    let d = p.corners.iter().map(|c| plane.at(&c.p)).collect::<Vec<_>>();
    let positive = d.iter().any(|v| v.is_positive());
    let negative = d.iter().any(|v| v.is_negative());
    if !positive && !negative {
        return Err(unsupported(
            "precise cut rejects coplanar source/cutter facet contact",
        ));
    }
    if !positive {
        return Ok((None, Some(p)));
    }
    if !negative {
        return Ok((Some(p), None));
    }
    let mut pos = vec![];
    let mut neg = vec![];
    for i in 0..p.corners.len() {
        let j = (i + 1) % p.corners.len();
        let c = &p.corners[i];
        if !d[i].is_negative() {
            pos.push(c.clone());
        }
        if !d[i].is_positive() {
            neg.push(c.clone());
        }
        if (d[i].is_negative() && d[j].is_positive()) || (d[i].is_positive() && d[j].is_negative())
        {
            let t = &d[i] / (&d[i] - &d[j]);
            let c = interpolate(c, &p.corners[j], &t)?;
            pos.push(c.clone());
            neg.push(c);
        }
    }
    let child = |corners: Vec<Corner>| {
        let mut q = p.clone();
        q.corners = corners;
        q.original = false;
        q
    };
    Ok((Some(child(pos)), Some(child(neg))))
}
fn selected(source: &PreciseMeshV1, faces: &[FaceId]) -> Result<Vec<Polygon>, ModelError> {
    validate(source)?;
    selected_validated(source, faces)
}
fn selected_validated(
    source: &PreciseMeshV1,
    faces: &[FaceId],
) -> Result<Vec<Polygon>, ModelError> {
    let ids = faces.iter().copied().collect::<BTreeSet<_>>();
    if faces.is_empty()
        || faces.len() > MAX_SOURCE_FACES
        || ids.len() != faces.len()
        || faces.iter().any(|id| !source.faces.contains_key(id))
    {
        return Err(invalid(
            "precise cut requires 1..2048 unique live complete-component faces",
        ));
    }
    let vertices = faces
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !ids.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "precise cut target must contain complete physical source components",
        ));
    }
    let mut subset = source.clone();
    subset.faces.retain(|id, _| ids.contains(id));
    crate::solid_orientation::certify_precise(&subset)?;
    let mut polygons = vec![];
    for id in faces {
        let f = &source.faces[id];
        for t in face_indices(source, f)? {
            if polygons.len() >= MAX_SOURCE_TRIANGLES {
                return Err(unsupported(
                    "precise cut source exceeds 2048 represented triangles",
                ));
            }
            let corners = t
                .into_iter()
                .map(|i| Corner {
                    p: point(source.vertices[&f.vertices[i]]),
                    uv: f.corner_uvs[i].map(|x| r(f64::from(x))),
                    color: source
                        .game_attributes
                        .colors
                        .get(id)
                        .map(|a| a[i].map(|x| r(f64::from(x)))),
                    uv1: source
                        .game_attributes
                        .uv1
                        .get(id)
                        .map(|a| a[i].map(|x| r(f64::from(x)))),
                })
                .collect();
            let source_triangle = Some(polygons.len());
            polygons.push(Polygon {
                corners,
                source_triangle,
                parent: Some(*id),
                material: f.material,
                shading: f.shading,
                original: true,
            });
        }
    }
    if polygons.len() > MAX_SOURCE_TRIANGLES {
        return Err(unsupported(
            "precise cut source exceeds 2048 represented triangles",
        ));
    }
    Ok(polygons)
}
fn exact_key(a: &Point, b: &Point) -> [Point; 2] {
    if a < b {
        [a.clone(), b.clone()]
    } else {
        [b.clone(), a.clone()]
    }
}
fn between(p: &Point, a: &Point, b: &Point) -> Option<R> {
    let d = esub(b, a);
    let k = (0..3).find(|&k| !d[k].is_zero())?;
    let t = (&p[k] - &a[k]) / &d[k];
    (t > R::zero() && t < r(1.) && (0..3).all(|k| &a[k] + &t * &d[k] == p[k])).then_some(t)
}
fn conform(polygons: &mut [Polygon], budget: &mut Budget) -> Result<(), ModelError> {
    let mut total_corners = polygons.iter().map(|p| p.corners.len()).sum::<usize>();
    if total_corners > MAX_CORNERS {
        return Err(unsupported("precise cut exceeds 32768 working corners"));
    }
    let points = polygons
        .iter()
        .flat_map(|p| p.corners.iter().map(|c| c.p.clone()))
        .collect::<BTreeSet<_>>();
    for p in polygons {
        let old = std::mem::take(&mut p.corners);
        for i in 0..old.len() {
            let a = &old[i];
            let b = &old[(i + 1) % old.len()];
            p.corners.push(a.clone());
            let mut inserts = vec![];
            for q in &points {
                budget.tick()?;
                if let Some(t) = between(q, &a.p, &b.p) {
                    if p.corners.len() + inserts.len() + old.len() - i > 128 {
                        return Err(unsupported(
                            "precise cut polygon exceeds 128 conformed corners",
                        ));
                    }
                    if total_corners >= MAX_CORNERS {
                        return Err(unsupported(
                            "precise cut exceeds 32768 working corners during conformity",
                        ));
                    }
                    total_corners += 1;
                    inserts.push((t, q));
                }
            }
            inserts.sort_by(|a, b| a.0.cmp(&b.0));
            if !inserts.is_empty() {
                p.original = false;
            }
            for (t, _) in inserts {
                p.corners.push(interpolate(a, b, &t)?);
            }
        }
        if p.corners.len() > 128 {
            return Err(unsupported(
                "precise cut polygon exceeds 128 conformed corners",
            ));
        }
    }
    Ok(())
}
#[derive(Clone)]
struct Ring {
    corners: Vec<Corner>,
    parents: BTreeSet<FaceId>,
}
fn boundary(polygons: &[Polygon]) -> Result<Vec<Ring>, ModelError> {
    if polygons.iter().map(|p| p.corners.len()).sum::<usize>() > MAX_CORNERS {
        return Err(unsupported("precise cut exceeds 32768 working corners"));
    }
    let mut incidence = BTreeMap::<[Point; 2], Vec<(Corner, Corner, Option<FaceId>)>>::new();
    for p in polygons {
        for i in 0..p.corners.len() {
            let (a, b) = (&p.corners[i], &p.corners[(i + 1) % p.corners.len()]);
            incidence.entry(exact_key(&a.p, &b.p)).or_default().push((
                a.clone(),
                b.clone(),
                p.parent,
            ));
        }
    }
    let mut next = BTreeMap::new();
    for owners in incidence.values() {
        match owners.as_slice() {
            [(a, b, parent)] => {
                if next
                    .insert(b.p.clone(), (b.clone(), a.p.clone(), *parent))
                    .is_some()
                {
                    return Err(unsupported("precise cut section branches or touches"));
                }
            }
            [(a, b, _), (c, d, _)] if a.p == d.p && b.p == c.p => (),
            _ => return Err(unsupported("precise cut nonmanifold boundary")),
        }
    }
    let mut rings = vec![];
    while let Some((start, _)) = next.first_key_value() {
        if rings.len() >= 64 {
            return Err(unsupported("precise cut section exceeds 64 loops"));
        }
        let start = start.clone();
        let mut q = start.clone();
        let mut corners = vec![];
        let mut parents = BTreeSet::new();
        loop {
            let (c, to, parent) = next
                .remove(&q)
                .ok_or_else(|| unsupported("precise cut open or pinched section"))?;
            if corners.len() >= 128 {
                return Err(unsupported(
                    "precise cut section exceeds 128 corners per loop",
                ));
            }
            corners.push(c);
            if let Some(p) = parent {
                parents.insert(p);
            }
            q = to;
            if q == start {
                break;
            }
        }
        if !(3..=128).contains(&corners.len()) || rings.len() >= 64 {
            return Err(unsupported(
                "precise cut section exceeds 64 loops or 3..128 corners",
            ));
        }
        rings.push(Ring { corners, parents });
    }
    Ok(rings)
}
fn axes(n: &Point) -> [usize; 2] {
    let k = (0..3).max_by(|&a, &b| n[a].abs().cmp(&n[b].abs())).unwrap();
    let mut axes = [(k + 1) % 3, (k + 2) % 3];
    if n[k].is_negative() {
        axes.swap(0, 1);
    }
    axes
}
fn area(ring: &Ring, axes: [usize; 2]) -> R {
    (0..ring.corners.len())
        .map(|i| {
            let a = &ring.corners[i].p;
            let b = &ring.corners[(i + 1) % ring.corners.len()].p;
            &a[axes[0]] * &b[axes[1]] - &a[axes[1]] * &b[axes[0]]
        })
        .sum()
}
fn contains(ring: &Ring, p: &Point, axes: [usize; 2]) -> bool {
    let [x, y] = axes;
    let mut inside = false;
    for i in 0..ring.corners.len() {
        let a = &ring.corners[i].p;
        let b = &ring.corners[(i + 1) % ring.corners.len()].p;
        if (a[y] > p[y]) != (b[y] > p[y]) {
            let q = &a[x] + (&p[y] - &a[y]) * (&b[x] - &a[x]) / (&b[y] - &a[y]);
            if p[x] < q {
                inside = !inside;
            }
        }
    }
    inside
}
fn groups(rings: &[Ring], n: &Point) -> Result<Vec<Vec<usize>>, ModelError> {
    let ax = axes(n);
    let a = rings.iter().map(|r| area(r, ax)).collect::<Vec<_>>();
    if a.iter().any(Zero::is_zero) {
        return Err(unsupported("precise cut zero area section"));
    }
    let mut groups = (0..rings.len())
        .filter(|&i| a[i].is_positive())
        .map(|i| vec![i])
        .collect::<Vec<_>>();
    for i in 0..rings.len() {
        if a[i].is_positive() {
            continue;
        }
        let owner = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| contains(&rings[g[0]], &rings[i].corners[0].p, ax))
            .min_by(|(_, g), (_, h)| a[g[0]].cmp(&a[h[0]]))
            .map(|(j, _)| j)
            .ok_or_else(|| unsupported("precise cut hole has no outer loop"))?;
        groups[owner].push(i);
        if groups[owner].len() > 17 {
            return Err(unsupported("precise cut cap exceeds 16 holes"));
        }
    }
    Ok(groups)
}
fn caps(
    polygons: &[Polygon],
    plane: &ExactPlane,
    material: u32,
) -> Result<Vec<Polygon>, ModelError> {
    caps_with_policy(polygons, plane, material, None, None)
}
fn caps_with_policy(
    polygons: &[Polygon],
    plane: &ExactPlane,
    material: u32,
    protected: Option<&BTreeSet<Point>>,
    mut budget: Option<&mut Budget>,
) -> Result<Vec<Polygon>, ModelError> {
    let mut rings = boundary(polygons)?;
    let boundary_points = rings
        .iter()
        .flat_map(|ring| ring.corners.iter().map(|c| c.p.clone()))
        .collect::<BTreeSet<_>>();
    let mut colors = BTreeMap::<Point, Option<[R; 4]>>::new();
    for corner in polygons
        .iter()
        .flat_map(|p| &p.corners)
        .filter(|c| boundary_points.contains(&c.p))
    {
        if colors
            .insert(corner.p.clone(), corner.color.clone())
            .is_some_and(|previous| previous != corner.color)
        {
            return Err(unsupported(
                "precise cut cap rejects ambiguous incoming/outgoing boundary corner colors",
            ));
        }
    }
    if let Some(protected) = protected {
        for ring in &mut rings {
            loop {
                let n = ring.corners.len();
                let mut removable = None;
                for i in 0..n {
                    if n > 3 && !protected.contains(&ring.corners[i].p) {
                        if let Some(b) = budget.as_deref_mut() {
                            b.tick()?;
                        }
                        if between(
                            &ring.corners[i].p,
                            &ring.corners[(i + n - 1) % n].p,
                            &ring.corners[(i + 1) % n].p,
                        )
                        .is_some()
                        {
                            removable = Some(i);
                            break;
                        }
                    }
                }
                if let Some(i) = removable {
                    ring.corners.remove(i);
                } else {
                    break;
                }
            }
        }
    }
    let groups = groups(&rings, &plane.n)?;
    let ax = axes(&plane.n);
    let mut out = vec![];
    for group in groups {
        let mut corners = vec![];
        let mut ranges = vec![];
        for i in group {
            let start = corners.len();
            corners.extend(rings[i].corners.clone());
            ranges.push(start..corners.len());
        }
        let ts = if protected.is_some() {
            let b = budget.as_deref_mut().ok_or_else(|| {
                invalid("precise cut rational triangulation requires its work budget")
            })?;
            triangulation::triangulate(&corners, &ranges, &plane.n, b)?
        } else {
            let points = corners
                .iter()
                .map(|c| Ok([rd(&c.p[ax[0]])?, rd(&c.p[ax[1]])?]))
                .collect::<Result<Vec<_>, ModelError>>()?;
            profile_triangulation::triangulate_connection_boundaries(&points, &ranges, 1.)?
        };
        let color_presence = corners
            .iter()
            .map(|c| c.color.is_some())
            .collect::<BTreeSet<_>>();
        let uv_presence = corners
            .iter()
            .map(|c| c.uv1.is_some())
            .collect::<BTreeSet<_>>();
        if color_presence.len() > 1 || uv_presence.len() > 1 {
            return Err(unsupported(
                "precise cut cap requires consistent boundary attribute channels",
            ));
        }
        for t in ts {
            let mut cs = t.map(|i| corners[i].clone());
            for (i, c) in cs.iter_mut().enumerate() {
                c.uv = if i == 0 {
                    [r(0.), r(0.)]
                } else if i == 1 {
                    [r(1.), r(0.)]
                } else {
                    [r(0.), r(1.)]
                };
                if c.uv1.is_some() {
                    c.uv1 = Some(c.uv.clone());
                }
            }
            if out.len() >= MAX_POLYGONS {
                return Err(unsupported("precise cut cap fragment budget exceeded"));
            }
            out.push(Polygon {
                corners: cs.to_vec(),
                source_triangle: None,
                parent: None,
                material,
                shading: FaceShading::Flat,
                original: false,
            });
        }
    }
    Ok(out)
}
// Intermediate prism caps are temporary triangulations. Cancel only their
// exact internal interfaces per cutter plane, preserve every source boundary
// station, and regenerate the new charts once on the final bounded wall domain.
// Input/output normals oppose the prism halfspace normals (subtraction walls).
fn coalesce_prism_caps(
    walls: Vec<Polygon>,
    planes: &[ExactPlane],
    source_fragments: &[Polygon],
    material: u32,
    budget: &mut Budget,
) -> Result<Vec<Polygon>, ModelError> {
    if walls
        .iter()
        .chain(source_fragments)
        .map(|p| p.corners.len())
        .sum::<usize>()
        > MAX_CORNERS
    {
        return Err(unsupported(
            "precise cut cap reconstruction exceeds 32768 working corners",
        ));
    }
    let protected = source_fragments
        .iter()
        .flat_map(|p| p.corners.iter().map(|c| c.p.clone()))
        .collect::<BTreeSet<_>>();
    let mut by_plane = BTreeMap::<usize, Vec<Polygon>>::new();
    for mut wall in walls {
        let mut owner = None;
        for (i, plane) in planes.iter().enumerate() {
            let mut on_plane = true;
            for c in &wall.corners {
                budget.tick()?;
                if !plane.at(&c.p).is_zero() {
                    on_plane = false;
                    break;
                }
            }
            if on_plane && owner.replace(i).is_some() {
                return Err(unsupported(
                    "precise generated cap lies on multiple cutter planes",
                ));
            }
        }
        let owner =
            owner.ok_or_else(|| invalid("precise generated cap lost its exact cutter plane"))?;
        // boundary() reverses exposed edges, so reverse the temporary patch to
        // obtain the original outward winding when reconstructing that patch.
        wall.corners.reverse();
        by_plane.entry(owner).or_default().push(wall);
    }
    let mut result = vec![];
    let mut reconstructed_corners = source_fragments
        .iter()
        .map(|p| p.corners.len())
        .sum::<usize>();
    for (i, facets) in by_plane {
        let rebuilt = caps_with_policy(
            &facets,
            &planes[i].flip(),
            material,
            Some(&protected),
            Some(&mut *budget),
        )?;
        if result.len() + rebuilt.len() > MAX_POLYGONS {
            return Err(unsupported(
                "precise cut cap reconstruction fragment budget exceeded",
            ));
        }
        let next = rebuilt.iter().map(|p| p.corners.len()).sum::<usize>();
        if reconstructed_corners + next > MAX_CORNERS {
            return Err(unsupported(
                "precise cut cap reconstruction exceeds 32768 working corners",
            ));
        }
        reconstructed_corners += next;
        result.extend(rebuilt);
    }
    Ok(result)
}
fn clip(
    polygons: Vec<Polygon>,
    plane: &ExactPlane,
    cap: bool,
    material: u32,
    budget: &mut Budget,
) -> Result<(Vec<Polygon>, Vec<Polygon>), ModelError> {
    let mut positive = vec![];
    let mut negative = vec![];
    for p in polygons {
        let (a, b) = split(p, plane, budget)?;
        if positive.len() + negative.len() + usize::from(a.is_some()) + usize::from(b.is_some())
            > MAX_POLYGONS
        {
            return Err(unsupported("precise cut fragment budget exceeded"));
        }
        positive.extend(a);
        negative.extend(b);
    }
    if positive.len() + negative.len() > MAX_POLYGONS {
        return Err(unsupported("precise cut fragment budget exceeded"));
    }
    if cap {
        if !positive.is_empty() {
            let cs = caps(&positive, &plane.flip(), material)?;
            if positive.len() + negative.len() + cs.len() > MAX_POLYGONS {
                return Err(unsupported("precise cut fragment budget exceeded"));
            }
            positive.extend(cs);
        }
        if !negative.is_empty() {
            let cs = caps(&negative, plane, material)?;
            if positive.len() + negative.len() + cs.len() > MAX_POLYGONS {
                return Err(unsupported("precise cut fragment budget exceeded"));
            }
            negative.extend(cs);
        }
    }
    Ok((positive, negative))
}
fn unit(n: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let m = n.into_iter().map(f64::abs).fold(0., f64::max);
    if !m.is_finite() || m == 0. {
        return Err(invalid("precise cut requires finite nonzero direction"));
    }
    let q = n.map(|x| x / m);
    let l = norm(q);
    Ok(q.map(|x| x / l))
}
fn profile_planes(p: &ProfileCutParams) -> Result<Vec<ExactPlane>, ModelError> {
    if !(3..=32).contains(&p.profile.len())
        || p.profile
            .iter()
            .flatten()
            .chain(&p.direction)
            .any(|v| !v.is_finite())
        || !p.depth.is_finite()
        || p.depth <= 0.
    {
        return Err(invalid(
            "precise profile cut needs 3..32 convex planar corners and positive finite depth",
        ));
    }
    let points = p.profile.iter().copied().map(point).collect::<Vec<_>>();
    let n = ecross(&esub(&points[1], &points[0]), &esub(&points[2], &points[1]));
    if n.iter().all(Zero::is_zero) {
        return Err(invalid("precise cutter has collapsed profile corner"));
    }
    let w = edot(&n, &points[0]);
    if points.iter().any(|q| edot(&n, q) != w) {
        return Err(unsupported(
            "precise cutter profile must be exactly planar in authored f64",
        ));
    }
    let d = point(p.direction);
    if ecross(&n, &d).iter().any(|v| !v.is_zero()) || edot(&n, &d) <= R::zero() {
        return Err(unsupported(
            "precise cutter direction must be positive parallel to profile normal",
        ));
    }
    let shift = unit(p.direction)?.map(|x| x * p.depth);
    if shift.iter().any(|v| !v.is_finite()) {
        return Err(unsupported(
            "precise cutter extrusion displacement overflows binary64",
        ));
    }
    let top_origin = std::array::from_fn(|k| p.profile[0][k] + shift[k]);
    if top_origin.iter().any(|v| !v.is_finite()) {
        return Err(unsupported(
            "precise cutter extruded profile overflows binary64",
        ));
    }
    let top = esub(&point(top_origin), &points[0]);
    if edot(&n, &top) <= R::zero() {
        return Err(unsupported("precise cutter depth collapses in binary64"));
    }
    let mut planes = vec![
        ExactPlane {
            n: n.clone().map(|v| -v),
            w: -w.clone(),
        },
        ExactPlane {
            n: n.clone(),
            w: &w + edot(&n, &top),
        },
    ];
    for i in 0..points.len() {
        let a = &points[i];
        let b = &points[(i + 1) % points.len()];
        let side = ecross(&esub(b, a), &n);
        let sw = edot(&side, a);
        if points
            .iter()
            .enumerate()
            .any(|(j, q)| j != i && j != (i + 1) % points.len() && edot(&side, q) >= sw)
        {
            return Err(unsupported(
                "precise cutter profile must be strictly convex and simple",
            ));
        }
        planes.push(ExactPlane { n: side, w: sw });
    }
    Ok(planes)
}
struct Output {
    /// Opt-in for union fragments; legacy cut triangulation stays unchanged.
    exact_polygon_triangulation: bool,
    mesh: PreciseMeshV1,
    anchors: BTreeMap<VertexId, [f64; 3]>,
    positions: Vec<PrecisePositionRecipeV1>,
    roles: BTreeMap<String, Vec<FaceId>>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
    edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
    cap_chart_edges: BTreeSet<[VertexId; 2]>,
    selected_vertices: BTreeSet<VertexId>,
    rational_targets: BTreeMap<VertexId, Point>,
    source_scale: f64,
}
fn smallest_triangle_diagnostic(
    mesh: &PreciseMeshV1,
    exact_targets: &BTreeMap<VertexId, Point>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
    caps: &[FaceId],
) -> Result<String, ModelError> {
    let mut smallest = triangles(mesh)?
        .into_iter()
        .map(|(face, ids, p)| {
            let area = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            let feature = (0..3)
                .map(|i| {
                    let edge = norm(sub(p[i], p[(i + 1) % 3]));
                    edge.min(area / edge)
                })
                .fold(f64::INFINITY, f64::min);
            let canonical = ids.map(|v| {
                exact_targets
                    .get(&v)
                    .cloned()
                    .unwrap_or_else(|| point(mesh.vertices[&v]))
            });
            let exact_collinear = ecross(
                &esub(&canonical[1], &canonical[0]),
                &esub(&canonical[2], &canonical[0]),
            )
            .iter()
            .all(Zero::is_zero);
            (feature, face, ids, p, exact_collinear)
        })
        .collect::<Vec<_>>();
    smallest.sort_by(|a, b| a.0.total_cmp(&b.0));
    smallest.truncate(8);
    Ok(format!(
        "{:?}",
        smallest
            .iter()
            .map(|(feature, face, ids, p, collinear)| (
                feature,
                face,
                ids,
                p,
                provenance.get(face).map(|parents| (
                    parents.len(),
                    parents.iter().take(4).copied().collect::<Vec<_>>()
                )),
                caps.contains(face),
                ("exact_collinear", collinear)
            ))
            .collect::<Vec<_>>()
    ))
}
fn alloc(m: &mut PreciseMeshV1) -> Result<u64, ModelError> {
    let id = m.next_id;
    m.next_id = id
        .checked_add(1)
        .ok_or_else(|| invalid("precise cut ID space exhausted"))?;
    Ok(id)
}
fn f32s<const N: usize>(p: &[R; N]) -> Result<[f32; N], ModelError> {
    let mut out = [0.; N];
    for i in 0..N {
        out[i] = rd(&p[i])? as f32;
        if !out[i].is_finite() {
            return Err(unsupported(
                "precise cut interpolated corner field exceeds finite f32",
            ));
        }
    }
    Ok(out)
}
fn polygon_triangles(p: &Polygon) -> Result<Vec<[usize; 3]>, ModelError> {
    if p.corners.len() == 3 {
        return Ok(vec![[0, 1, 2]]);
    }
    let first = &p.corners[0].p;
    let n = (1..p.corners.len() - 1)
        .map(|i| {
            ecross(
                &esub(&p.corners[i].p, first),
                &esub(&p.corners[i + 1].p, first),
            )
        })
        .find(|n| n.iter().any(|v| !v.is_zero()))
        .ok_or_else(|| unsupported("precise cut collapsed polygon"))?;
    let ax = axes(&n);
    let points = p
        .corners
        .iter()
        .map(|c| Ok([rd(&c.p[ax[0]])?, rd(&c.p[ax[1]])?]))
        .collect::<Result<Vec<_>, ModelError>>()?;
    profile_triangulation::triangulate_connection_boundaries(
        &points,
        std::slice::from_ref(&(0..points.len())),
        1.,
    )
}
impl Output {
    fn new(source: &PreciseMeshV1, faces: &[FaceId]) -> Self {
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        let mut mesh = source.clone();
        mesh.faces.retain(|id, _| !selected.contains(id));
        mesh.game_attributes
            .colors
            .retain(|id, _| !selected.contains(id));
        mesh.game_attributes
            .uv1
            .retain(|id, _| !selected.contains(id));
        let mut roles = [
            "faces",
            "positive",
            "negative",
            "caps",
            "walls",
            "untouched",
        ]
        .into_iter()
        .map(|n| (n.into(), vec![]))
        .collect::<BTreeMap<_, _>>();
        roles.insert("untouched".into(), mesh.faces.keys().copied().collect());
        Self {
            exact_polygon_triangulation: false,
            mesh,
            anchors: BTreeMap::new(),
            positions: vec![],
            roles,
            provenance: BTreeMap::new(),
            edge_attributes: BTreeMap::new(),
            cap_chart_edges: BTreeSet::new(),
            selected_vertices: faces
                .iter()
                .flat_map(|id| source.faces[id].vertices.iter().copied())
                .collect(),
            rational_targets: BTreeMap::new(),
            source_scale: f64::INFINITY,
        }
    }
    fn append(
        &mut self,
        source: &PreciseMeshV1,
        selected: &[FaceId],
        mut polygons: Vec<Polygon>,
        shift: [f64; 3],
        role: &str,
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        if polygons.len() > MAX_POLYGONS {
            return Err(unsupported("precise cut output polygon budget exceeded"));
        }
        conform(&mut polygons, budget)?;
        let zero_shift = shift == [0.; 3];
        let mut unchanged = BTreeSet::new();
        if zero_shift {
            let mut by_parent = BTreeMap::<FaceId, Vec<&Polygon>>::new();
            for p in &polygons {
                if let Some(id) = p.parent {
                    by_parent.entry(id).or_default().push(p);
                }
            }
            for (id, ps) in by_parent {
                if ps.iter().all(|p| p.original)
                    && ps.len() == face_indices(source, &source.faces[&id])?.len()
                {
                    unchanged.insert(id);
                }
            }
        }
        let mut coordinates = BTreeMap::<Point, VertexId>::new();
        // Retained source coordinates are never reconstructed through any scalar conversion.
        if zero_shift {
            for &v in &self.selected_vertices {
                coordinates.entry(point(source.vertices[&v])).or_insert(v);
            }
        }
        let mut rounded = BTreeMap::<[u64; 3], Point>::new();
        for p in coordinates.keys() {
            rounded.insert(fp(p)?.map(f64::to_bits), p.clone());
        }
        let scale = dimensional::feature(source, selected)?;
        self.source_scale = self.source_scale.min(scale);
        let source_edges = source
            .edges
            .values()
            .map(|e| (key(e.vertices), e))
            .collect::<BTreeMap<_, _>>();
        let original_points = source
            .vertices
            .iter()
            .map(|(&v, &p)| (v, point(p)))
            .collect::<BTreeMap<_, _>>();
        for id in &unchanged {
            let f = source.faces[id].clone();
            self.mesh.faces.insert(*id, f);
            if let Some(c) = source.game_attributes.colors.get(id) {
                self.mesh.game_attributes.colors.insert(*id, c.clone());
            }
            if let Some(c) = source.game_attributes.uv1.get(id) {
                self.mesh.game_attributes.uv1.insert(*id, c.clone());
            }
            self.roles.get_mut("faces").unwrap().push(*id);
            self.roles.get_mut(role).unwrap().push(*id);
        }
        for p in polygons {
            if p.parent.is_some_and(|id| unchanged.contains(&id)) {
                continue;
            }
            let ts = if self.exact_polygon_triangulation {
                union::triangulate_polygon(&p, budget)?
            } else {
                polygon_triangles(&p)?
            };
            let mut vertices = vec![];
            for c in &p.corners {
                let target_exact = std::array::from_fn(|k| &c.p[k] + r(shift[k]));
                let target = fp(&target_exact)?;
                let target_key = target.map(f64::to_bits);
                if let Some(old) = rounded.insert(target_key, target_exact.clone())
                    && old != target_exact
                {
                    return Err(unsupported(
                        "precise cut binary64 conversion collides distinct exact vertices",
                    ));
                }
                for k in 0..3 {
                    let error = (r(target[k]) - &target_exact[k]).abs();
                    if error > r(scale * 1e-12) {
                        return Err(unsupported(
                            "precise cut rational conversion exceeds feature-relative bound",
                        ));
                    }
                }
                let v = if let Some(v) = coordinates.get(&target_exact) {
                    *v
                } else {
                    if self.positions.len() >= 8192 || self.mesh.vertices.len() >= 100000 {
                        return Err(unsupported("precise cut final vertex budget exceeded"));
                    }
                    let v = VertexId(alloc(&mut self.mesh)?);
                    self.mesh.vertices.insert(v, target);
                    self.anchors.insert(v, target);
                    self.rational_targets.insert(v, target_exact.clone());
                    self.positions.push(PrecisePositionRecipeV1 {
                        vertex: v,
                        anchor_vertex: v,
                        anchor: target,
                        residual: [0.; 3],
                        offset: [0.; 3],
                        target,
                        max_error: scale * 1e-12,
                    });
                    coordinates.insert(target_exact, v);
                    v
                };
                vertices.push(v);
            }
            // Split descendants of authored edges inherit seam/crease metadata;
            // facet diagonals and cutting seams are independent generated edges.
            for i in 0..p.corners.len() {
                let j = (i + 1) % p.corners.len();
                let a = &p.corners[i].p;
                let b = &p.corners[j].p;
                let pair = key([vertices[i], vertices[j]]);
                let mut attrs = None;
                for (old, e) in &source_edges {
                    budget.tick()?;
                    let x = &original_points[&old[0]];
                    let y = &original_points[&old[1]];
                    if (a == x || a == y || between(a, x, y).is_some())
                        && (b == x || b == y || between(b, x, y).is_some())
                    {
                        attrs = Some((e.seam, e.crease));
                        break;
                    }
                }
                if p.parent.is_none() {
                    self.cap_chart_edges.insert(pair);
                }
                if let Some(a) = attrs {
                    self.edge_attributes.insert(pair, a);
                } else if p.parent.is_none() {
                    self.edge_attributes.entry(pair).or_insert((true, 0.));
                }
            }
            for t in ts {
                if self.roles["faces"].len() >= 8192 || self.mesh.faces.len() >= 100000 {
                    return Err(unsupported("precise cut final face budget exceeded"));
                }
                let id = FaceId(alloc(&mut self.mesh)?);
                let cs = t.map(|i| &p.corners[i]);
                self.mesh.faces.insert(
                    id,
                    PolyFace {
                        vertices: t.map(|i| vertices[i]).to_vec(),
                        corner_uvs: cs
                            .iter()
                            .map(|c| f32s(&c.uv))
                            .collect::<Result<Vec<_>, _>>()?,
                        material: p.material,
                        shading: p.shading,
                        hole_starts: vec![],
                        hole_names: vec![],
                        quad_diagonal: None,
                    },
                );
                if cs[0].color.is_some() {
                    self.mesh.game_attributes.colors.insert(
                        id,
                        cs.iter()
                            .map(|c| f32s(c.color.as_ref().unwrap()))
                            .collect::<Result<Vec<_>, _>>()?,
                    );
                }
                if cs[0].uv1.is_some() {
                    self.mesh.game_attributes.uv1.insert(
                        id,
                        cs.iter()
                            .map(|c| f32s(c.uv1.as_ref().unwrap()))
                            .collect::<Result<Vec<_>, _>>()?,
                    );
                }
                self.provenance.insert(
                    id,
                    p.parent.map_or_else(|| selected.to_vec(), |id| vec![id]),
                );
                self.roles.get_mut("faces").unwrap().push(id);
                self.roles.get_mut(role).unwrap().push(id);
                if p.parent.is_none() {
                    self.roles.get_mut("caps").unwrap().push(id);
                    if role == "walls" { /* already listed in wall role */ }
                }
            }
        }
        Ok(())
    }
    fn finish(mut self) -> Result<Self, ModelError> {
        let used = self
            .mesh
            .faces
            .values()
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        self.mesh
            .vertices
            .retain(|id, _| !self.selected_vertices.contains(id) || used.contains(id));
        // Independent cap charts always own seams. Apply after all source field
        // inheritance so polygon visitation order cannot overwrite this policy.
        for pair in &self.cap_chart_edges {
            self.edge_attributes.entry(*pair).or_insert((false, 0.)).0 = true;
        }
        subdivision::rebuild_edges(&mut self.mesh, &self.edge_attributes)?;
        if self.mesh.faces.len() > 100000
            || self.roles["faces"].len() > 8192
            || self.positions.len() > 8192
        {
            return Err(unsupported("precise cut final entity budget exceeded"));
        }
        let scale = dimensional::feature(
            &self.mesh,
            &self.mesh.faces.keys().copied().collect::<Vec<_>>(),
        )?;
        for recipe in &mut self.positions {
            if recipe
                .target
                .iter()
                .any(|x| !x.is_finite() || x.abs() > scale * 1e8)
            {
                return Err(unsupported(format!(
                    "precise cut exceeds represented feature-relative coordinate range 1e8: vertex={} target={:?} source_feature={:.17e} result_feature={:.17e} smallest_triangles={}",
                    recipe.vertex.0,
                    recipe.target,
                    self.source_scale,
                    scale,
                    smallest_triangle_diagnostic(
                        &self.mesh,
                        &self.rational_targets,
                        &self.provenance,
                        &self.roles["caps"]
                    )?
                )));
            }
            let bound = scale.min(self.source_scale) * 1e-12;
            for k in 0..3 {
                if (r(recipe.target[k]) - &self.rational_targets[&recipe.vertex][k]).abs()
                    > r(bound)
                {
                    let error = rd(&(r(recipe.target[k])
                        - &self.rational_targets[&recipe.vertex][k])
                        .abs())?;
                    return Err(unsupported(format!(
                        "precise cut rational conversion exceeds source/result feature-relative bound: vertex={} axis={} target={:?} error={:.17e} bound={:.17e} source_feature={:.17e} result_feature={:.17e} smallest_triangles={}",
                        recipe.vertex.0,
                        k,
                        recipe.target,
                        error,
                        bound,
                        self.source_scale,
                        scale,
                        smallest_triangle_diagnostic(
                            &self.mesh,
                            &self.rational_targets,
                            &self.provenance,
                            &self.roles["caps"]
                        )?
                    )));
                }
            }
            recipe.max_error = bound;
        }
        for ids in self.roles.values_mut() {
            ids.sort();
            ids.dedup();
        }
        Ok(self)
    }
}
fn compute(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    operation: &CutOperation,
) -> Result<Output, ModelError> {
    let polygons = selected(source, faces)?;
    if let CutOperation::OrdinaryTrimConditioned {
        max_rounding_error,
        protected_feature,
        ..
    } = operation
        && (!max_rounding_error.is_finite()
            || *max_rounding_error < 0.
            || protected_feature.is_nan()
            || *protected_feature <= 0.)
    {
        return Err(invalid(
            "ordinary conditioned trim requires finite nonnegative error and positive protected feature",
        ));
    }
    let mut budget = Budget::default();
    let mut output = Output::new(source, faces);
    let mut opposite_caps = Vec::new();
    match operation {
        CutOperation::Trim { params: p }
        | CutOperation::OrdinaryTrimConditioned { params: p, .. } => {
            if p.keep == crate::boolean::CutSide::Both {
                return Err(invalid(
                    "precise trim accepts one side; use precise bisect with separation for both",
                ));
            }
            let plane = ExactPlane::new(&p.plane)?;
            let (pos, neg) = clip(polygons, &plane, p.cap, p.material, &mut budget)?;
            let (q, other, role) = if p.keep == crate::boolean::CutSide::Positive {
                (pos, neg, "positive")
            } else {
                (neg, pos, "negative")
            };
            if matches!(operation, CutOperation::OrdinaryTrimConditioned { .. }) && p.cap {
                opposite_caps = other.into_iter().filter(|p| p.parent.is_none()).collect();
            }
            if q.is_empty() {
                return Err(unsupported(
                    "precise trim would remove the entire selected source",
                ));
            }
            output.append(source, faces, q, [0.; 3], role, &mut budget)?;
        }
        CutOperation::Bisect { params: p } => {
            if !p.separation.is_finite() || p.separation <= 0. {
                return Err(invalid(
                    "precise bisect requires explicit positive finite separation",
                ));
            }
            let plane = ExactPlane::new(&p.plane)?;
            let (pos, neg) = clip(polygons, &plane, p.cap, p.material, &mut budget)?;
            if pos.is_empty() || neg.is_empty() {
                return Err(unsupported(
                    "precise bisect plane must divide the selected source",
                ));
            }
            let unit = unit(p.plane.normal)?;
            for (q, sign, role) in [(pos, 1., "positive"), (neg, -1., "negative")] {
                let shift = unit.map(|n| sign * n * p.separation * 0.5);
                if shift == [0.; 3] {
                    return Err(unsupported("precise bisect separation collapses"));
                }
                output.append(source, faces, q, shift, role, &mut budget)?;
            }
        }
        CutOperation::Profile { params: p } => {
            let planes = profile_planes(p)?;
            let immutable_source_triangles = polygons.clone();
            let mut inside = polygons;
            let mut outside = vec![];
            for plane in &planes {
                if inside.is_empty() {
                    break;
                }
                let (pos, neg) = clip(inside, plane, true, p.material, &mut budget)?;
                for q in pos.into_iter().filter(|q| q.parent.is_some()) {
                    if outside.len() >= MAX_POLYGONS {
                        return Err(unsupported(
                            "precise cut accumulated fragment budget exceeded",
                        ));
                    }
                    outside.push(q);
                }
                inside = neg;
            }
            if inside.is_empty() || outside.is_empty() || inside.iter().all(|q| q.parent.is_none())
            {
                return Err(unsupported(
                    "precise profile cutter must intersect source facets without removing the whole selected solid",
                ));
            }
            // Sequential halfspaces partition remote source triangles before a
            // later halfspace proves they miss the finite prism. Restore exactly
            // those immutable physical triangle domains rather than publishing
            // unnecessary intersections and rounded recipes outside the cutter.
            let mut restore = BTreeSet::new();
            for original in &immutable_source_triangles {
                let mut candidate = Some(original.clone());
                for plane in &planes {
                    let Some(piece) = candidate.take() else {
                        break;
                    };
                    candidate = split(piece, plane, &mut budget)?.1;
                }
                if candidate.is_none() {
                    restore.insert(original.source_triangle.unwrap());
                }
            }
            outside.retain(|q| {
                !q.source_triangle
                    .is_some_and(|domain| restore.contains(&domain))
            });
            for original in immutable_source_triangles
                .into_iter()
                .filter(|q| restore.contains(&q.source_triangle.unwrap()))
            {
                if outside.len() >= MAX_POLYGONS {
                    return Err(unsupported(
                        "precise cut accumulated fragment budget exceeded",
                    ));
                }
                outside.push(original);
            }
            let mut walls = inside
                .into_iter()
                .filter(|q| q.parent.is_none())
                .collect::<Vec<_>>();
            if walls.is_empty() {
                return Err(unsupported(
                    "precise profile cutter has no physical intersection",
                ));
            }
            for q in &mut walls {
                q.corners.reverse();
            }
            walls = coalesce_prism_caps(walls, &planes, &outside, p.material, &mut budget)?;
            if outside.len() + walls.len() > MAX_POLYGONS {
                return Err(unsupported(
                    "precise cut accumulated fragment budget exceeded",
                ));
            }
            outside.extend(walls);
            output.append(source, faces, outside, [0.; 3], "walls", &mut budget)?;
            let all = output.roles["walls"].clone();
            let caps = output.roles["caps"]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>();
            output.roles.insert(
                "walls".into(),
                all.into_iter().filter(|id| caps.contains(id)).collect(),
            );
        }
    }
    let mut output = output.finish()?;
    if let CutOperation::OrdinaryTrimConditioned {
        max_rounding_error,
        protected_feature,
        ..
    } = operation
    {
        // Optional bounded admission returns the exact default on any failed
        // proof. The chosen topology still receives all ordinary/precise checks.
        let _ = ordinary_cap::condition(
            &mut output,
            opposite_caps,
            source,
            *max_rounding_error,
            *protected_feature,
            &mut budget,
        );
    }
    Ok(output)
}
fn make_plan(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    operation: CutOperation,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let out = compute(source, faces, &operation)?;
    plan_from_output(source, faces, operation, out)
}
fn plan_from_output(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    operation: CutOperation,
    out: Output,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let closed = match &operation {
        CutOperation::Trim { params } | CutOperation::OrdinaryTrimConditioned { params, .. } => {
            params.cap
        }
        CutOperation::Bisect { params } => params.cap,
        CutOperation::Profile { .. } => true,
    };
    let check = CutPlacementCheck {
        source: Box::new(source.clone()),
        faces: faces.to_vec(),
        operation,
    };
    let mut checks = vec![PreciseGeometryCheckV1::CutPlacement {
        check: Box::new(check),
    }];
    if closed {
        checks.push(PreciseGeometryCheckV1::ConstructedSolid {
            faces: out.roles["faces"].clone(),
        });
    }
    let plan = PreciseOperationPlanV1 {
        source: source.clone(),
        topology: out.mesh,
        positions: out.positions,
        authored_anchors: out.anchors,
        geometry_checks: checks,
        audit: None,
        output_roles: out.roles,
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance: out.provenance,
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}
// The ordinary publisher needs exact (not already binary64-rounded) targets
// for its independent authored binary32 conversion limit. Both callers share
// precisely the existing compute/plan validation and retain their own executor
// publication contracts. No precise predicate or tolerance changes here.
pub(crate) struct OrdinaryTrimData {
    pub(crate) plan: PreciseOperationPlanV1,
    pub(crate) targets: BTreeMap<VertexId, [R; 3]>,
    pub(crate) source_scale: f64,
}
pub(crate) fn ordinary_trim_data(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &TrimParams,
    max_rounding_error: f64,
    protected_feature: f64,
) -> Result<OrdinaryTrimData, ModelError> {
    let operation = CutOperation::OrdinaryTrimConditioned {
        params: params.clone(),
        max_rounding_error,
        protected_feature,
    };
    let out = compute(source, faces, &operation)?;
    let targets = out.rational_targets.clone();
    let source_scale = out.source_scale;
    let plan = plan_from_output(source, faces, operation, out)?;
    Ok(OrdinaryTrimData {
        plan,
        targets,
        source_scale,
    })
}
pub fn plan_trim(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &TrimParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    make_plan(
        source,
        faces,
        CutOperation::Trim {
            params: params.clone(),
        },
    )
}
pub fn plan_bisect(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &BisectParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    make_plan(
        source,
        faces,
        CutOperation::Bisect {
            params: params.clone(),
        },
    )
}
pub fn plan_profile_cut(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &ProfileCutParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    make_plan(
        source,
        faces,
        CutOperation::Profile {
            params: params.clone(),
        },
    )
}
pub(super) fn check_binding(
    plan: &PreciseOperationPlanV1,
    check: &CutPlacementCheck,
) -> Result<(), ModelError> {
    if !reconstruction::source_equal(&plan.source, &check.source) {
        return Err(invalid(
            "precise cut retained source differs from immutable plan source",
        ));
    }
    let expected = compute(&check.source, &check.faces, &check.operation)?;
    if plan.output_roles != expected.roles
        || plan.provenance != expected.provenance
        || plan.authored_anchors != expected.anchors
        || plan.positions != expected.positions
        || !plan.vertex_roles.is_empty()
        || !plan.edge_roles.is_empty()
        || plan.audit.is_some()
    {
        return Err(invalid(
            "precise cut retained recipes, ancestry or named roles differ from source-bound construction",
        ));
    }
    Ok(())
}
pub(super) fn check_placement(
    mesh: &PreciseMeshV1,
    check: &CutPlacementCheck,
) -> Result<(), ModelError> {
    let expected = compute(&check.source, &check.faces, &check.operation)?.mesh;
    if !reconstruction::source_equal(&expected, mesh) {
        return Err(unsupported(
            "precise cut represented output differs from exact source-bound construction",
        ));
    }
    Ok(())
}

// Construction diagonals can add exact collinear section stations. Constructor
// profiles require physical corners, so remove only exactly collinear stations
// in the immutable rational domain; all contributing face ancestry is retained.
fn simplify_section_ring(ring: &mut Ring) -> Result<(), ModelError> {
    loop {
        let n = ring.corners.len();
        let redundant = (0..n).find(|&i| {
            let a = &ring.corners[(i + n - 1) % n].p;
            let b = &ring.corners[i].p;
            let c = &ring.corners[(i + 1) % n].p;
            between(b, a, c).is_some()
        });
        if let Some(i) = redundant {
            ring.corners.remove(i);
        } else {
            break;
        }
    }
    if !(3..=64).contains(&ring.corners.len()) {
        return Err(unsupported(
            "precise reusable section profile exceeds 3..64 physical corners per loop",
        ));
    }
    Ok(())
}
/// Read-only ordered sections retain rational canonical vertices through loop
/// assembly; world coordinates and reusable frame profiles are rounded once.
pub fn inspect_section(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    plane: &Plane,
) -> Result<SectionReport, ModelError> {
    let exact = ExactPlane::new(plane)?;
    let mut budget = Budget::default();
    let polygons = selected(source, faces)?;
    let (_, negative) = clip(polygons, &exact, false, 0, &mut budget)?;
    let mut rings = boundary(&negative)?;
    for ring in &mut rings {
        simplify_section_ring(ring)?;
    }
    if rings.is_empty() {
        return Err(unsupported(
            "precise section plane has no transverse closed section",
        ));
    }
    let grouped = groups(&rings, &exact.n)?;
    let normal = unit(plane.normal)?;
    let axis = (0..3)
        .min_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let mut reference = [0.; 3];
    reference[axis] = 1.;
    let x = unit(cross(reference, normal))?;
    let y = cross(normal, x);
    let frame = SectionFrame {
        origin: plane.origin,
        x,
        y,
        normal,
    };
    let scale = dimensional::feature(source, faces)?;
    let project = |p: [f64; 3]| -> Result<[f64; 2], ModelError> {
        let d = sub(p, frame.origin);
        let q = [dot(d, x), dot(d, y)];
        let back = std::array::from_fn(|k| frame.origin[k] + x[k] * q[0] + y[k] * q[1]);
        if d.iter().chain(&q).chain(&back).any(|v| !v.is_finite())
            || norm(sub(back, p)) > scale * 1e-12
        {
            return Err(unsupported(
                "precise section reusable frame roundtrip exceeds feature-relative bound",
            ));
        }
        Ok(q)
    };
    let section_point = |p: &Point| -> Result<[f64; 3], ModelError> {
        let q = fp(p)?;
        if (0..3).any(|k| (r(q[k]) - &p[k]).abs() > r(scale * 1e-12)) {
            return Err(unsupported(
                "precise section conversion exceeds source feature-relative bound",
            ));
        }
        Ok(q)
    };
    let mut regions = vec![];
    for group in grouped {
        if group.iter().map(|&i| rings[i].corners.len()).sum::<usize>() > 64 {
            return Err(unsupported(
                "precise reusable section profile exceeds 64 total outer/hole corners",
            ));
        }
        let outer = rings[group[0]]
            .corners
            .iter()
            .map(|c| section_point(&c.p))
            .collect::<Result<Vec<_>, _>>()?;
        let holes = group[1..]
            .iter()
            .map(|&i| {
                rings[i]
                    .corners
                    .iter()
                    .map(|c| section_point(&c.p))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let parents = group
            .iter()
            .flat_map(|&i| rings[i].parents.iter().copied())
            .collect::<BTreeSet<_>>();
        let profile = profile_solid::ProfileSource {
            outer: outer
                .iter()
                .copied()
                .map(project)
                .collect::<Result<Vec<_>, _>>()?,
            holes: holes
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    Ok(profile_solid::ProfileHole {
                        name: format!("section_hole_{i}"),
                        points: h
                            .iter()
                            .copied()
                            .map(project)
                            .collect::<Result<Vec<_>, ModelError>>()?,
                    })
                })
                .collect::<Result<Vec<_>, ModelError>>()?,
            detail_roles: false,
            material: 0,
            shading: FaceShading::Flat,
            colors: None,
            uv1: false,
        };
        let mut flat = profile.outer.clone();
        let mut ranges = std::iter::once(0..flat.len()).collect::<Vec<_>>();
        for h in &profile.holes {
            let start = flat.len();
            flat.extend(&h.points);
            ranges.push(start..flat.len());
        }
        profile_triangulation::check(&flat, &ranges)?;
        regions.push(SectionRegion {
            outer,
            holes,
            profile,
            source_faces: parents.into_iter().collect(),
        });
    }
    Ok(SectionReport { frame, regions })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solid(hole: bool) -> PreciseMeshV1 {
        let profile = profile_solid::ProfileSource {
            outer: vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
            holes: if hole {
                vec![profile_solid::ProfileHole {
                    name: "bore".into(),
                    points: vec![[-0.5, -0.5], [-0.5, 0.5], [0.5, 0.5], [0.5, -0.5]],
                }]
            } else {
                vec![]
            },
            detail_roles: false,
            material: 7,
            shading: FaceShading::Flat,
            colors: Some(vec![[0.25, 0.5, 0.75, 1.]; if hole { 8 } else { 4 }]),
            uv1: true,
        };
        execute_reference(
            &profile_solid::build(
                &PreciseMeshV1::default(),
                &profile,
                &profile_solid::Params::Draft {
                    height: 2.,
                    top_offset: 0.,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn all(m: &PreciseMeshV1) -> Vec<FaceId> {
        m.faces.keys().copied().collect()
    }
    fn plane() -> Plane {
        Plane {
            origin: [0., 0., 0.75],
            normal: [0., 0., 1.],
        }
    }
    fn volume(m: &PreciseMeshV1) -> f64 {
        triangles(m)
            .unwrap()
            .iter()
            .map(|(_, _, p)| dot(p[0], cross(p[1], p[2])) / 6.)
            .sum()
    }
    #[test]
    fn transverse_trim_preserves_source_bits_fields_and_volume() {
        let mut source = solid(false);
        for p in source.vertices.values_mut() {
            p[0] += 0.000000000123;
        }
        let original = source.clone();
        let plan = plan_trim(
            &source,
            &all(&source),
            &TrimParams {
                plane: plane(),
                keep: crate::boolean::CutSide::Negative,
                cap: true,
                material: 11,
            },
        )
        .unwrap();
        let result = execute_reference(&plan).unwrap();
        assert!((volume(&result) - 3.).abs() < 1e-12);
        assert_eq!(source, original);
        assert!(!plan.output_roles["caps"].is_empty());
        for (&id, p) in &source.vertices {
            if let Some(actual) = result.vertices.get(&id) {
                assert_eq!(actual.map(f64::to_bits), p.map(f64::to_bits));
            }
        }
        for (&id, parents) in &plan.provenance {
            if parents.len() == 1 {
                let parent = &source.faces[&parents[0]];
                assert_eq!(result.faces[&id].material, parent.material);
                assert_eq!(result.faces[&id].shading, parent.shading);
                assert!(
                    result.game_attributes.colors[&id]
                        .iter()
                        .all(|c| *c == [0.25, 0.5, 0.75, 1.])
                );
            }
        }
        assert!(result.faces.values().all(|f| !f.corner_uvs.is_empty()));
    }
    #[test]
    fn holed_sections_are_ordered_reusable_and_capped_without_filling_holes() {
        let source = solid(true);
        let before = source.clone();
        let section = inspect_section(&source, &all(&source), &plane()).unwrap();
        assert_eq!(source, before);
        assert_eq!(section.regions.len(), 1);
        assert_eq!(section.regions[0].holes.len(), 1);
        assert_eq!(section.regions[0].profile.holes.len(), 1);
        let reused = profile_solid::build(
            &PreciseMeshV1::default(),
            &section.regions[0].profile,
            &profile_solid::Params::Draft {
                height: 1.,
                top_offset: 0.,
            },
        )
        .unwrap();
        assert!((volume(&execute_reference(&reused).unwrap()) - 3.).abs() < 1e-12);
        let plan = plan_trim(
            &source,
            &all(&source),
            &TrimParams {
                plane: plane(),
                keep: crate::boolean::CutSide::Negative,
                cap: true,
                material: 3,
            },
        )
        .unwrap();
        let result = execute_reference(&plan).unwrap();
        assert!((volume(&result) - 2.25).abs() < 1e-12);
        crate::solid_orientation::certify_precise(&result).unwrap();
    }
    #[test]
    fn bisect_has_named_separated_halves_and_exact_transport_guard() {
        let source = solid(false);
        let params = BisectParams {
            plane: plane(),
            cap: true,
            material: 3,
            separation: 0.25,
        };
        let plan = plan_bisect(&source, &all(&source), &params).unwrap();
        let result = execute_reference(&plan).unwrap();
        assert!((volume(&result) - 8.).abs() < 1e-12);
        for (name, sign) in [("positive", 1.), ("negative", -1.)] {
            assert!(!plan.output_roles[name].is_empty());
            for id in &plan.output_roles[name] {
                for v in &result.faces[id].vertices {
                    assert!(sign * (result.vertices[v][2] - 0.75) >= 0.125);
                }
            }
        }
        let mut outputs = plan
            .positions
            .iter()
            .map(evaluate_residual_pair)
            .collect::<Vec<_>>();
        outputs[0][0][0] = 1e-14;
        assert!(publish(&plan, &outputs).is_err());
        let mut forged = plan.clone();
        let check = forged
            .geometry_checks
            .iter_mut()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::CutPlacement { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        check.source.vertices.values_mut().next().unwrap()[0] += 0.01;
        assert!(validate_plan(&forged).is_err());
        assert!(
            plan_bisect(
                &source,
                &all(&source),
                &BisectParams {
                    separation: 0.,
                    ..params
                }
            )
            .is_err()
        );
    }
    #[test]
    fn bounded_convex_prism_bores_multiple_physical_facets() {
        let source = solid(false);
        let p = ProfileCutParams {
            profile: vec![
                [-0.25, -0.25, -1.],
                [0.25, -0.25, -1.],
                [0.25, 0.25, -1.],
                [-0.25, 0.25, -1.],
            ],
            direction: [0., 0., 1.],
            depth: 4.,
            material: 13,
        };
        let plan = plan_profile_cut(&source, &all(&source), &p).unwrap();
        let result = execute_reference(&plan).unwrap();
        assert!((volume(&result) - 7.5).abs() < 1e-12);
        assert!(!plan.output_roles["walls"].is_empty());
        assert_eq!(plan.output_roles["walls"], plan.output_roles["caps"]);
        crate::solid_orientation::certify_precise(&result).unwrap();
        let section = inspect_section(&result, &all(&result), &plane()).unwrap();
        assert_eq!(section.regions[0].holes.len(), 1);
        let interior = ProfileCutParams {
            profile: p.profile.iter().map(|q| [q[0], q[1], 0.5]).collect(),
            depth: 0.5,
            ..p.clone()
        };
        assert!(plan_profile_cut(&source, &all(&source), &interior).is_err());
        let mut concave = p.clone();
        concave.profile[1] = [0., 0., -1.];
        assert!(plan_profile_cut(&source, &all(&source), &concave).is_err());
    }
    #[test]
    fn partial_components_coplanar_faces_and_open_sources_reject() {
        let source = solid(false);
        assert!(
            plan_trim(
                &source,
                &all(&source)[..1],
                &TrimParams {
                    plane: plane(),
                    keep: crate::boolean::CutSide::Negative,
                    cap: true,
                    material: 0
                }
            )
            .is_err()
        );
        let boundary = Plane {
            origin: [0., 0., 0.],
            normal: [0., 0., 1.],
        };
        assert!(inspect_section(&source, &all(&source), &boundary).is_err());
        let p = plan_trim(
            &source,
            &all(&source),
            &TrimParams {
                plane: plane(),
                keep: crate::boolean::CutSide::Negative,
                cap: false,
                material: 0,
            },
        )
        .unwrap();
        let open = execute_reference(&p).unwrap();
        assert!(
            inspect_section(
                &open,
                &all(&open),
                &Plane {
                    origin: [0., 0., 0.5],
                    normal: [0., 0., 1.]
                }
            )
            .is_err()
        );
    }
    #[test]
    fn unrelated_component_is_retained_with_topology_and_fields() {
        let source = solid(false);
        let extra = constructors::profile_sweep(
            &source,
            &profile_solid::ProfileSource {
                outer: vec![[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]],
                holes: vec![],
                detail_roles: false,
                material: 5,
                shading: FaceShading::Flat,
                colors: None,
                uv1: false,
            },
            &constructors::SweepParams {
                path: vec![[5., 0., 0.], [5., 0., 1.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let joined = execute_reference(&extra).unwrap();
        let result = execute_reference(
            &plan_trim(
                &joined,
                &all(&source),
                &TrimParams {
                    plane: plane(),
                    keep: crate::boolean::CutSide::Negative,
                    cap: true,
                    material: 0,
                },
            )
            .unwrap(),
        )
        .unwrap();
        for (&id, f) in &joined.faces {
            if !source.faces.contains_key(&id) {
                assert_eq!(&result.faces[&id], f);
                for v in &f.vertices {
                    assert_eq!(
                        result.vertices[v].map(f64::to_bits),
                        joined.vertices[v].map(f64::to_bits)
                    );
                }
            }
        }
    }
    #[test]
    fn ambiguous_cap_colors_reject_and_preexisting_isolated_vertices_survive() {
        let mut source = solid(false);
        let id = VertexId(source.next_id);
        source.next_id += 1;
        source.vertices.insert(id, [-1., -1., 0.75]);
        let result = execute_reference(
            &plan_trim(
                &source,
                &all(&source),
                &TrimParams {
                    plane: plane(),
                    keep: crate::boolean::CutSide::Negative,
                    cap: true,
                    material: 0,
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(result.vertices[&id], [-1., -1., 0.75]);
        let used = result
            .faces
            .values()
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        assert!(
            !used.contains(&id),
            "isolated source vertex at a cut intersection must remain isolated"
        );
        assert!(result.vertices.keys().all(|v| *v == id || used.contains(v)));
        let wall = *source
            .faces
            .iter()
            .find(|(_, f)| f.vertices.len() == 4)
            .unwrap()
            .0;
        source
            .game_attributes
            .colors
            .insert(wall, vec![[1., 0., 0., 1.]; 4]);
        let error = plan_trim(
            &source,
            &all(&source),
            &TrimParams {
                plane: plane(),
                keep: crate::boolean::CutSide::Negative,
                cap: true,
                material: 0,
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("ambiguous incoming/outgoing boundary corner colors"),
            "{error}"
        );
        // Uncapped retained source fields have independent charts and can remain discontinuous.
        plan_trim(
            &source,
            &all(&source),
            &TrimParams {
                plane: plane(),
                keep: crate::boolean::CutSide::Negative,
                cap: false,
                material: 0,
            },
        )
        .unwrap();
    }

    #[test]
    fn extreme_finite_cut_controls_never_panic() {
        let source = solid(false);
        let faces = all(&source);
        let huge = ProfileCutParams {
            profile: vec![
                [-1., -1., f64::MAX],
                [1., -1., f64::MAX],
                [1., 1., f64::MAX],
                [-1., 1., f64::MAX],
            ],
            direction: [0., 0., f64::MAX],
            depth: f64::MAX,
            material: 0,
        };
        let attempted = std::panic::catch_unwind(|| plan_profile_cut(&source, &faces, &huge));
        assert!(attempted.is_ok());
        assert!(attempted.unwrap().is_err());
        let microscopic = Plane {
            origin: [0., 0., 0.75],
            normal: [0., 0., f64::from_bits(1)],
        };
        let attempted = std::panic::catch_unwind(|| {
            plan_trim(
                &source,
                &faces,
                &TrimParams {
                    plane: microscopic,
                    keep: crate::boolean::CutSide::Negative,
                    cap: true,
                    material: 0,
                },
            )
        });
        assert!(attempted.is_ok());
        assert!(attempted.unwrap().is_ok());
        let far = Plane {
            origin: [f64::MAX; 3],
            normal: [f64::MAX, f64::MAX, -f64::MAX],
        };
        let attempted = std::panic::catch_unwind(|| inspect_section(&source, &faces, &far));
        assert!(attempted.is_ok());
        assert!(attempted.unwrap().is_err());
    }
    #[test]
    fn cap_chart_seams_override_inherited_seam_but_keep_source_crease() {
        let mut source = solid(false);
        for edge in source.edges.values_mut() {
            edge.seam = false;
            edge.crease = 0.25;
        }
        let params = TrimParams {
            plane: Plane {
                origin: [0.; 3],
                normal: [1., 1., 0.],
            },
            keep: crate::boolean::CutSide::Negative,
            cap: true,
            material: 0,
        };
        let plan = plan_trim(&source, &all(&source), &params).unwrap();
        let result = execute_reference(&plan).unwrap();
        let cap_pairs = plan.output_roles["caps"]
            .iter()
            .flat_map(|id| {
                let f = &result.faces[id];
                (0..3).map(move |i| key([f.vertices[i], f.vertices[(i + 1) % 3]]))
            })
            .collect::<BTreeSet<_>>();
        let mut inherited_cap_edges = 0;
        for edge in result.edges.values() {
            if cap_pairs.contains(&key(edge.vertices)) {
                assert!(edge.seam);
                if source
                    .edges
                    .values()
                    .any(|old| key(old.vertices) == key(edge.vertices))
                {
                    assert_eq!(edge.crease, 0.25);
                    let [a, b] = edge.vertices.map(|v| result.vertices[&v]);
                    if a[0] == b[0] && a[1] == b[1] && a[2] != b[2] {
                        inherited_cap_edges += 1;
                    }
                }
            }
        }
        assert_eq!(inherited_cap_edges, 2);
    }
    #[test]
    fn profile_restores_disjoint_triangle_of_partially_cut_parent_quad() {
        let source = solid(false);
        let params = ProfileCutParams {
            profile: vec![
                [0.75, -0.125, 0.2],
                [1.25, -0.125, 0.2],
                [1.25, 0.125, 0.2],
                [0.75, 0.125, 0.2],
            ],
            direction: [0., 0., 1.],
            depth: 0.4,
            material: 0,
        };
        let plan = plan_profile_cut(&source, &all(&source), &params).unwrap();
        let result = execute_reference(&plan).unwrap();
        let (&parent, face) = source
            .faces
            .iter()
            .find(|(_, f)| {
                f.vertices.len() == 4 && f.vertices.iter().all(|v| source.vertices[v][0] == 1.)
            })
            .unwrap();
        let physical = face_indices(&source, face).unwrap();
        let restored = physical
            .iter()
            .find(|t| {
                t.iter()
                    .map(|&i| source.vertices[&face.vertices[i]][2])
                    .sum::<f64>()
                    > 3.
            })
            .unwrap();
        let original = restored.map(|i| source.vertices[&face.vertices[i]]);
        let e0 = sub(original[1], original[0]);
        let e1 = sub(original[2], original[0]);
        let aa = dot(e0, e0);
        let ab = dot(e0, e1);
        let bb = dot(e1, e1);
        let determinant = aa * bb - ab * ab;
        let inside = |p: [f64; 3]| {
            let d = sub(p, original[0]);
            let a = (dot(d, e0) * bb - dot(d, e1) * ab) / determinant;
            let b = (dot(d, e1) * aa - dot(d, e0) * ab) / determinant;
            a >= -1e-12 && b >= -1e-12 && a + b <= 1. + 1e-12
        };
        let mut covered = 0.;
        for (id, f) in &result.faces {
            if plan.provenance.get(id) != Some(&vec![parent]) {
                continue;
            }
            let p: [_; 3] = std::array::from_fn(|i| result.vertices[&f.vertices[i]]);
            if p.iter().all(|&p| inside(p)) {
                covered += norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            }
        }
        assert!((covered - norm(cross(e0, e1))).abs() < 1e-12);
        assert!(!result.faces.contains_key(&parent));
        assert!((volume(&result) - 7.975).abs() < 1e-12);
    }

    #[test]
    fn profile_preserves_exact_remote_component_despite_intermediate_plane_crossings() {
        let local = solid(false);
        let remote = constructors::profile_sweep(
            &local,
            &profile_solid::ProfileSource {
                outer: vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
                holes: vec![],
                detail_roles: false,
                material: 7,
                shading: FaceShading::Flat,
                colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 4]),
                uv1: true,
            },
            &constructors::SweepParams {
                path: vec![[5., 0., 0.], [5., 0., 2.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let source = execute_reference(&remote).unwrap();
        let params = ProfileCutParams {
            profile: vec![
                [-0.25, -0.25, -1.],
                [0.25, -0.25, -1.],
                [0.25, 0.25, -1.],
                [-0.25, 0.25, -1.],
            ],
            direction: [0., 0., 1.],
            depth: 4.,
            material: 0,
        };
        let plan = plan_profile_cut(&source, &all(&source), &params).unwrap();
        let result = execute_reference(&plan).unwrap();
        for (&id, face) in source
            .faces
            .iter()
            .filter(|(id, _)| !local.faces.contains_key(id))
        {
            assert_eq!(result.faces.get(&id), Some(face));
            assert_eq!(
                result.game_attributes.colors.get(&id),
                source.game_attributes.colors.get(&id)
            );
            assert_eq!(
                result.game_attributes.uv1.get(&id),
                source.game_attributes.uv1.get(&id)
            );
        }
        assert!(plan.positions.iter().all(|r| r.target[0] < 2.));
        assert!((volume(&result) - 15.5).abs() < 1e-12);
    }
    #[test]
    fn conformity_enforces_total_corner_budget_before_collecting_insertions() {
        let source = solid(false);
        let triangle = selected(&source, &all(&source)).unwrap().remove(0);
        let mut polygons = vec![triangle.clone(); (MAX_CORNERS - 4) / 3];
        let mut split_edge = triangle.clone();
        let midpoint = interpolate(&triangle.corners[0], &triangle.corners[1], &r(0.5)).unwrap();
        split_edge.corners.insert(1, midpoint);
        polygons.push(split_edge);
        assert_eq!(
            polygons.iter().map(|p| p.corners.len()).sum::<usize>(),
            MAX_CORNERS - 1
        );
        let mut budget = Budget::default();
        let error = conform(&mut polygons, &mut budget).unwrap_err().to_string();
        assert!(
            error.contains("32768 working corners during conformity"),
            "{error}"
        );
        assert!(
            budget.0 < 100,
            "resource guard must reject at the first excess insertion"
        );
        assert!(polygons.iter().map(|p| p.corners.len()).sum::<usize>() <= MAX_CORNERS);
    }
    #[test]
    fn final_prism_caps_remove_only_exact_internal_plane_intersection_stations() {
        let corner = |p: [f64; 3]| Corner {
            p: point(p),
            uv: [r(0.), r(0.)],
            color: Some([r(0.25), r(0.5), r(0.75), r(1.)]),
            uv1: Some([r(0.), r(0.)]),
        };
        let polygon = |points: Vec<[f64; 3]>, parent| Polygon {
            corners: points.into_iter().map(corner).collect(),
            source_triangle: None,
            parent,
            material: 0,
            shading: FaceShading::Flat,
            original: false,
        };
        let a = 0.5;
        let b = 0.5 + 2f64.powi(-20);
        let xpoints = [
            [0., 0., 1.],
            [0., 0., 0.],
            [0., a, 0.],
            [0., b, 0.],
            [0., 1., 0.],
            [0., 1., 1.],
        ];
        let zpoints = [
            [1., 0., 0.],
            [0., 0., 0.],
            [0., a, 0.],
            [0., b, 0.],
            [0., 1., 0.],
            [1., 1., 0.],
        ];
        let fan = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]];
        let mut walls = vec![];
        for t in fan {
            let mut x = t.map(|i| xpoints[i]).to_vec();
            x.reverse();
            walls.push(polygon(x, None));
            walls.push(polygon(t.map(|i| zpoints[i]).to_vec(), None));
        }
        let source = vec![
            polygon(
                vec![[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
                Some(FaceId(1)),
            ),
            polygon(
                vec![[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
                Some(FaceId(2)),
            ),
            polygon(
                vec![[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
                Some(FaceId(3)),
            ),
            polygon(
                vec![[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
                Some(FaceId(4)),
            ),
        ];
        let before = source.clone();
        let planes = [
            ExactPlane::new(&Plane {
                origin: [0.; 3],
                normal: [1., 0., 0.],
            })
            .unwrap(),
            ExactPlane::new(&Plane {
                origin: [0.; 3],
                normal: [0., 0., 1.],
            })
            .unwrap(),
        ];
        let rebuilt =
            coalesce_prism_caps(walls, &planes, &source, 0, &mut Budget::default()).unwrap();
        assert_eq!(rebuilt.len(), 4);
        let points = rebuilt
            .iter()
            .flat_map(|p| p.corners.iter().map(|c| c.p.clone()))
            .collect::<BTreeSet<_>>();
        assert!(!points.contains(&point([0., a, 0.])));
        assert!(!points.contains(&point([0., b, 0.])));
        for p in xpoints
            .into_iter()
            .chain(zpoints)
            .filter(|p| p[1] == 0. || p[1] == 1.)
        {
            assert!(points.contains(&point(p)));
        }
        let mut signed_volume = 0.;
        let mut cap_area = 0.;
        for p in source.iter().chain(&rebuilt) {
            for t in polygon_triangles(p).unwrap() {
                let q = t.map(|i| fp(&p.corners[i].p).unwrap());
                signed_volume += dot(q[0], cross(q[1], q[2])) / 6.;
                if p.parent.is_none() {
                    cap_area += norm(cross(sub(q[1], q[0]), sub(q[2], q[0]))) / 2.;
                }
            }
        }
        assert!((signed_volume - 1.).abs() < 1e-12);
        assert_eq!(cap_area, 2.);
        assert!(source.iter().zip(before).all(|(a, b)| {
            a.corners
                .iter()
                .zip(b.corners)
                .all(|(a, b)| a.p == b.p && a.color == b.color && a.uv1 == b.uv1)
        }));
    }
    #[test]
    fn exact_ring_triangulation_preserves_orientation_reversing_source_chain_and_hole() {
        let fraction = |n: &str, d: &str| R::new(n.parse().unwrap(), d.parse().unwrap());
        // Inline exact intersections reconstructed from the retained changed
        // intake. No ignored fixture is needed to reproduce the sign reversal.
        let coordinates = [
            [
                ("-7", "16"),
                (
                    "-44563926198047872972063399862414650409561917233",
                    "81102028542668610854935758368637376603025833984",
                ),
            ],
            [
                (
                    "-43460085223658145302516360920705",
                    "101870146719040346171632777166848",
                ),
                (
                    "-56434579253520611030308098881283",
                    "101870146719040346171632777166848",
                ),
            ],
            [
                (
                    "-150569489205584472951954044124545",
                    "407480586876161384686531108667392",
                ),
                (
                    "-58844354847914750185258523824287",
                    "101870146719040346171632777166848",
                ),
            ],
            [
                (
                    "-17915690515132656166299716834869550605590758717",
                    "57347794350505982336916728165599503371863064576",
                ),
                (
                    "-61254130442308889340208948767291",
                    "101870146719040346171632777166848",
                ),
            ],
        ];
        let z = fraction("8219069319951155", "4503599627370496");
        let chain = coordinates.map(|p| {
            [
                fraction(p[0].0, p[0].1),
                fraction(p[1].0, p[1].1),
                z.clone(),
            ]
        });
        let determinant =
            |a: &Point, b: &Point, c: &Point| ecross(&esub(b, a), &esub(c, a))[2].clone();
        assert!(determinant(&chain[0], &chain[1], &chain[2]).is_positive());
        assert!(determinant(&chain[0], &chain[2], &chain[3]).is_positive());
        let rounded = chain.iter().map(|p| fp(p).unwrap()).collect::<Vec<_>>();
        let rounded_exact = rounded.iter().copied().map(point).collect::<Vec<_>>();
        assert!(determinant(&rounded_exact[0], &rounded_exact[1], &rounded_exact[2]).is_negative());
        let corner = |p: Point| Corner {
            p,
            uv: [r(0.), r(0.)],
            color: Some([r(0.25), r(0.5), r(0.75), r(1.)]),
            uv1: Some([r(0.), r(0.)]),
        };
        let normal = point([0., 0., -1.]);
        let raw = chain[..3].iter().cloned().map(corner).collect::<Vec<_>>();
        assert!(
            triangulation::triangulate(
                &raw,
                std::slice::from_ref(&(0..3)),
                &normal,
                &mut Budget::default()
            )
            .is_err()
        );
        // The existing helper sees only projected binary64 values and accepts
        // this ear, although it reverses the original canonical ring domain.
        let projected = rounded[..3]
            .iter()
            .map(|p| [p[1], p[0]])
            .collect::<Vec<_>>();
        assert!(
            profile_triangulation::triangulate_connection_boundaries(
                &projected,
                std::slice::from_ref(&(0..3)),
                1.
            )
            .is_ok()
        );
        let mut points = chain.to_vec();
        points.push([chain[3][0].clone(), r(-0.9), z.clone()]);
        points.push([chain[0][0].clone(), r(-0.9), z.clone()]);
        // Clockwise outer strip and strictly contained counterclockwise hole.
        for [x, y] in [
            [-0.41, -0.83],
            [-0.34, -0.83],
            [-0.34, -0.76],
            [-0.41, -0.76],
        ] {
            points.push([r(x), r(y), z.clone()]);
        }
        let corners = points.into_iter().map(corner).collect::<Vec<_>>();
        let triangles =
            triangulation::triangulate(&corners, &[0..6, 6..10], &normal, &mut Budget::default())
                .unwrap();
        let mut boundary = BTreeMap::<[usize; 2], usize>::new();
        let mut actual_area = R::zero();
        let mut minimum = R::from_integer(1.into());
        for &t in &triangles {
            let p = t.map(|i| &corners[i].p);
            let n = ecross(&esub(p[1], p[0]), &esub(p[2], p[0]));
            assert!(edot(&n, &normal).is_positive());
            actual_area += edot(&n, &normal);
            let edges = (0..3)
                .map(|i| {
                    let e = esub(p[(i + 1) % 3], p[i]);
                    edot(&e, &e)
                })
                .collect::<Vec<_>>();
            minimum = minimum
                .min(edges.iter().min().unwrap().clone())
                .min(edot(&n, &n) / edges.iter().max().unwrap());
            for i in 0..3 {
                *boundary.entry([t[i], t[(i + 1) % 3]]).or_default() += 1;
            }
        }
        let mut expected_area = R::zero();
        for ring in [0..6, 6..10] {
            for i in ring.clone() {
                let next = if i + 1 == ring.end { ring.start } else { i + 1 };
                assert_eq!(boundary.get(&[i, next]), Some(&1));
                assert!(!boundary.contains_key(&[next, i]));
                let (a, b) = (&corners[i].p, &corners[next].p);
                expected_area += &a[1] * &b[0] - &a[0] * &b[1];
            }
        }
        assert_eq!(actual_area, expected_area);
        assert!(
            minimum > r(1e-8),
            "canonical stations must connect to distant boundaries rather than form tiny ears"
        );
        for i in 0..corners.len() {
            assert!(triangles.iter().any(|t| t.contains(&i)));
        }
    }
    #[test]
    fn true_tiny_protected_cutter_boundary_edge_still_rejects() {
        let source = solid(false);
        let width = 2f64.powi(-40);
        let params = ProfileCutParams {
            profile: vec![
                [-0.5, -0.25, -1.],
                [-0.5 + width, -0.25, -1.],
                [-0.5 + width, 0.25, -1.],
                [-0.5, 0.25, -1.],
            ],
            direction: [0., 0., 1.],
            depth: 4.,
            material: 0,
        };
        let error = plan_profile_cut(&source, &all(&source), &params)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("represented feature-relative coordinate range"),
            "{error}"
        );
    }
}
