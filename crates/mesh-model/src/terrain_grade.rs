//! Exact-cut bounded pad grading with a pinned original-terrain transition boundary.
use super::*;
use crate::terrain_footprint::{copy_corners, plane_height, polygon_triangles, triangles, weights};
use crate::terrain_strip::{
    Rational, RationalPoint, clip_rational, orient, rational_area, rational_cross, rational_height,
    rational_polygon,
};
use num_traits::{Signed, ToPrimitive, Zero};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainGradeParams {
    pub footprint: Vec<[f64; 2]>,
    pub transition: Vec<[f64; 2]>,
    /// z = z0 + dx*x + dy*y on the exact authored footprint.
    pub plane: [f64; 3],
    pub max_displacement: f64,
}
#[derive(Clone)]
struct Region {
    polygon: Vec<RationalPoint>,
    values: [i32; 3],
}
#[derive(Clone)]
struct Fragment {
    polygon: Vec<RationalPoint>,
    parent: usize,
    role: usize,
}
#[derive(Clone)]
struct Node {
    id: VertexId,
    z: Rational,
}
fn between(p: &RationalPoint, a: &RationalPoint, b: &RationalPoint) -> bool {
    rational_cross(a, b, p).is_zero()
        && (0..2).all(|i| p[i] >= a[i] && p[i] <= b[i] || p[i] >= b[i] && p[i] <= a[i])
}
fn half(
    poly: &[RationalPoint],
    a: &RationalPoint,
    b: &RationalPoint,
    inside: bool,
) -> Vec<RationalPoint> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let x = &poly[i];
        let y = &poly[(i + 1) % poly.len()];
        let dx = rational_cross(a, b, x);
        let dy = rational_cross(a, b, y);
        let ix = if inside {
            dx >= Rational::zero()
        } else {
            dx <= Rational::zero()
        };
        let iy = if inside {
            dy >= Rational::zero()
        } else {
            dy <= Rational::zero()
        };
        if ix {
            out.push(x.clone());
        }
        if ix != iy {
            let t = &dx / (&dx - &dy);
            out.push(std::array::from_fn(|k| &x[k] + &t * (&y[k] - &x[k])));
        }
    }
    out.dedup();
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}
fn positive(poly: &[RationalPoint]) -> bool {
    poly.len() >= 3 && rational_area(poly) > Rational::zero()
}
fn blend(p: &RationalPoint, regions: &[Region]) -> Rational {
    for r in regions {
        if (0..3)
            .all(|i| rational_cross(&r.polygon[i], &r.polygon[(i + 1) % 3], p) >= Rational::zero())
        {
            let d = rational_cross(&r.polygon[0], &r.polygon[1], &r.polygon[2]);
            let u = rational_cross(&r.polygon[0], p, &r.polygon[2]) / &d;
            let v = rational_cross(&r.polygon[0], &r.polygon[1], p) / d;
            return Rational::from_integer(r.values[0].into())
                + u * Rational::from_integer((r.values[1] - r.values[0]).into())
                + v * Rational::from_integer((r.values[2] - r.values[0]).into());
        }
    }
    Rational::zero()
}
struct Builder<'a> {
    mesh: PolyMesh,
    nodes: BTreeMap<RationalPoint, Node>,
    represented: BTreeMap<[u32; 2], RationalPoint>,
    regions: &'a [Region],
    params: &'a TerrainGradeParams,
    terrain: &'a [[[f64; 3]; 3]],
    targets: Option<&'a [[[f64; 3]; 3]]>,
}
impl Builder<'_> {
    fn node(
        &mut self,
        xy: RationalPoint,
        terrain: Rational,
        existing: Option<VertexId>,
    ) -> Result<VertexId, ModelError> {
        let w = blend(&xy, self.regions);
        let target = plane_height(&xy, self.params.plane);
        let z = if let Some(targets) = self.targets {
            let value = targets
                .iter()
                .find(|t| {
                    let q = rational_polygon(&t.map(|v| [v[0], v[1]]));
                    (0..3).all(|i| rational_cross(&q[i], &q[(i + 1) % 3], &xy) >= Rational::zero())
                })
                .map_or_else(Rational::zero, |t| rational_height(&xy, *t));
            &terrain * (Rational::from_integer(1.into()) - w) + value
        } else {
            &terrain + w * (target - &terrain)
        };
        if (&z - &terrain).abs() > Rational::from_float(self.params.max_displacement).unwrap() {
            return Err(unsupported("grade exceeds max_displacement"));
        }
        if let Some(old) = self.nodes.get(&xy) {
            if old.z != z {
                return Err(unsupported("grade has inconsistent shared terrain height"));
            }
            return Ok(old.id);
        }
        let p = [
            xy[0].to_f64().unwrap() as f32,
            xy[1].to_f64().unwrap() as f32,
            z.to_f64().unwrap() as f32,
        ];
        if p.iter().any(|v| !v.is_finite()) {
            return Err(unsupported("graded point is not representable"));
        }
        let represented_xy = [f64::from(p[0]), f64::from(p[1])];
        let represented_point = rational_polygon(&[represented_xy])[0].clone();
        let triangle = self
            .terrain
            .iter()
            .find(|t| {
                (0..3).all(|i| {
                    orient(
                        [t[i][0], t[i][1]],
                        [t[(i + 1) % 3][0], t[(i + 1) % 3][1]],
                        represented_xy,
                    ) >= 0
                })
            })
            .ok_or_else(|| unsupported("represented grade vertex leaves selected terrain"))?;
        let original_at_publication = rational_height(&represented_point, *triangle);
        let published = Rational::from_float(f64::from(p[2])).unwrap();
        if (published - original_at_publication).abs()
            > Rational::from_float(self.params.max_displacement).unwrap()
        {
            return Err(unsupported("represented grade exceeds max_displacement"));
        }
        let key = [p[0].to_bits(), p[1].to_bits()];
        if self.represented.get(&key).is_some_and(|old| old != &xy) {
            return Err(unsupported(
                "distinct authored grade vertices collapse at represented boundary",
            ));
        }
        self.represented.insert(key, xy.clone());
        let id = if let Some(id) = existing {
            self.mesh.vertices.insert(id, p);
            id
        } else {
            add_vertex(&mut self.mesh, p)?
        };
        self.nodes.insert(xy, Node { id, z });
        if self.nodes.len() > 8192 {
            return Err(unsupported("grade exceeds 8192 cut vertices"));
        }
        Ok(id)
    }
}
fn boundary(poly: &[RationalPoint], nodes: &BTreeMap<RationalPoint, Node>) -> Vec<RationalPoint> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let a = &poly[i];
        let b = &poly[(i + 1) % poly.len()];
        out.push(a.clone());
        let axis = usize::from(a[0] == b[0]);
        let mut middle = nodes
            .keys()
            .filter(|p| *p != a && *p != b && between(p, a, b))
            .cloned()
            .collect::<Vec<_>>();
        middle.sort_by(|p, q| {
            if a[axis] < b[axis] {
                p[axis].cmp(&q[axis])
            } else {
                q[axis].cmp(&p[axis])
            }
        });
        out.extend(middle);
    }
    out
}
fn xyz(p: [f32; 3]) -> [Rational; 3] {
    p.map(|v| Rational::from_float(f64::from(v)).unwrap())
}
fn segment_parameter(p: &[Rational; 3], a: &[Rational; 3], b: &[Rational; 3]) -> Option<Rational> {
    let axis = (0..3).find(|&i| a[i] != b[i])?;
    let t = (&p[axis] - &a[axis]) / (&b[axis] - &a[axis]);
    (t > Rational::zero()
        && t < Rational::from_integer(1.into())
        && (0..3).all(|i| p[i] == &a[i] + &t * (&b[i] - &a[i])))
    .then_some(t)
}
fn generic_corners(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    parent: FaceId,
    id: FaceId,
    ws: &[Vec<f64>],
) {
    let f = &source.faces[&parent];
    let interp = |a: &[[f32; 2]], w: &[f64]| {
        std::array::from_fn(|k| {
            a.iter()
                .zip(w)
                .map(|(v, w)| f64::from(v[k]) * w)
                .sum::<f64>() as f32
        })
    };
    let out = mesh.faces.get_mut(&id).unwrap();
    out.shading = f.shading;
    out.corner_uvs = ws.iter().map(|w| interp(&f.corner_uvs, w)).collect();
    if let Some(v) = source.game_attributes.uv1.get(&parent) {
        mesh.game_attributes
            .uv1
            .insert(id, ws.iter().map(|w| interp(v, w)).collect());
    }
    if let Some(v) = source.game_attributes.colors.get(&parent) {
        mesh.game_attributes.colors.insert(
            id,
            ws.iter()
                .map(|w| {
                    std::array::from_fn(|k| {
                        v.iter()
                            .zip(w)
                            .map(|(v, w)| f64::from(v[k]) * w)
                            .sum::<f64>() as f32
                    })
                })
                .collect(),
        );
    }
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainGradeParams,
) -> Result<OperationPlan, ModelError> {
    plan_with_targets(source, faces, p, None)
}
pub(crate) fn plan_with_targets(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainGradeParams,
    targets: Option<&[[[f64; 3]; 3]]>,
) -> Result<OperationPlan, ModelError> {
    if p.plane.iter().any(|v| !v.is_finite())
        || !p.max_displacement.is_finite()
        || p.max_displacement <= 0.
        || p.max_displacement > 1e6
        || p.footprint.len() != p.transition.len()
    {
        return Err(invalid(
            "grade requires finite plane, displacement in (0,1e6], and matching footprint/transition corners",
        ));
    }
    let inner = polygon_triangles(&p.footprint, 16)?;
    polygon_triangles(&p.transition, 16)?;
    let n = p.footprint.len();
    for poly in [&p.footprint, &p.transition] {
        if (0..n).any(|i| orient(poly[i], poly[(i + 1) % n], poly[(i + 2) % n]) <= 0) {
            return Err(unsupported(
                "grade footprint and transition must be strictly convex CCW",
            ));
        }
    }
    if p.footprint
        .iter()
        .any(|&v| (0..n).any(|i| orient(p.transition[i], p.transition[(i + 1) % n], v) <= 0))
    {
        return Err(unsupported(
            "grade footprint must be strictly inside transition",
        ));
    }
    let (parents, ts) = triangles(source, faces)?;
    terrain_strip::audit_top_disk(source, faces)?;
    terrain_strip::exact_polygons(&p.transition, &ts).ok_or_else(|| {
        unsupported("grade transition is not completely covered by selected terrain")
    })?;
    let mut target_field = Vec::new();
    let mut regions = inner
        .into_iter()
        .map(|v| Region {
            polygon: rational_polygon(&v.map(|i| p.footprint[i])),
            values: [1, 1, 1],
        })
        .collect::<Vec<_>>();
    if let Some(targets) = targets {
        regions = targets
            .iter()
            .map(|t| Region {
                polygon: rational_polygon(&t.map(|v| [v[0], v[1]])),
                values: [1, 1, 1],
            })
            .collect();
        target_field.extend_from_slice(targets);
    }
    let pad_regions = regions.len();
    for i in 0..n {
        let j = (i + 1) % n;
        for (q, values) in [
            (
                [p.transition[i], p.transition[j], p.footprint[j]],
                [0, 0, 1],
            ),
            ([p.transition[i], p.footprint[j], p.footprint[i]], [0, 1, 1]),
        ] {
            if orient(q[0], q[1], q[2]) <= 0 {
                return Err(unsupported("grade transition correspondence folds"));
            }
            if let Some(targets) = targets {
                let heights = q.map(|xy| {
                    if p.transition.contains(&xy) {
                        return 0.;
                    }
                    targets
                        .iter()
                        .flat_map(|t| t.iter())
                        .find(|v| [v[0], v[1]] == xy)
                        .unwrap()[2]
                });
                target_field.push(std::array::from_fn(|i| [q[i][0], q[i][1], heights[i]]));
            }
            regions.push(Region {
                polygon: rational_polygon(&q),
                values,
            });
        }
    }
    let sum = regions
        .iter()
        .map(|r| rational_area(&r.polygon))
        .sum::<Rational>();
    if sum != rational_area(&rational_polygon(&p.transition)) {
        return Err(unsupported(
            "grade transition does not partition its outer footprint",
        ));
    }
    // Every region is a triangle; strict CCW nested convex loops with corresponding
    // nonfolded quads provide a nonoverlapping annulus.
    let outer = rational_polygon(&p.transition);
    let mut fragments = Vec::new();
    for (index, t) in ts.iter().enumerate() {
        let original = rational_polygon(&t.map(|v| [v[0], v[1]]));
        if !terrain_strip::interiors_overlap(&t.map(|v| [v[0], v[1]]), &p.transition) {
            fragments.push(Fragment {
                polygon: original,
                parent: index,
                role: 2,
            });
            continue;
        }
        let mut remaining = original.clone();
        let start = fragments.len();
        for i in 0..n {
            let outside = half(&remaining, &outer[i], &outer[(i + 1) % n], false);
            if positive(&outside) {
                fragments.push(Fragment {
                    polygon: outside,
                    parent: index,
                    role: 2,
                });
            }
            remaining = half(&remaining, &outer[i], &outer[(i + 1) % n], true);
        }
        for (r, region) in regions.iter().enumerate() {
            let poly = clip_rational(&region.polygon, &original);
            if positive(&poly) {
                fragments.push(Fragment {
                    polygon: poly,
                    parent: index,
                    role: usize::from(r >= pad_regions),
                });
            }
        }
        if fragments[start..]
            .iter()
            .map(|f| rational_area(&f.polygon))
            .sum::<Rational>()
            != rational_area(&original)
        {
            return Err(unsupported("grade exact cuts do not cover source triangle"));
        }
    }
    if fragments.len() > 8192 {
        return Err(unsupported("grade exceeds 8192 cut regions"));
    }
    let mut b = Builder {
        mesh: source.clone(),
        nodes: BTreeMap::new(),
        represented: BTreeMap::new(),
        regions: &regions,
        params: p,
        terrain: &ts,
        targets: targets.map(|_| target_field.as_slice()),
    };
    let mut original_xy = BTreeMap::new();
    for parent in &parents {
        for &v in &source.faces[parent].vertices {
            let pos = source.vertices[&v];
            let xy = rational_polygon(&[[f64::from(pos[0]), f64::from(pos[1])]])[0].clone();
            if original_xy
                .insert(xy.clone(), v)
                .is_some_and(|old| old != v)
            {
                return Err(unsupported("grade target has coincident unjoined vertices"));
            }
            b.node(
                xy,
                Rational::from_float(f64::from(pos[2])).unwrap(),
                Some(v),
            )?;
        }
    }
    for f in &fragments {
        for xy in &f.polygon {
            b.node(
                xy.clone(),
                rational_height(xy, ts[f.parent]),
                original_xy.get(xy).copied(),
            )?;
        }
    }
    let selected = parents.iter().copied().collect::<BTreeSet<_>>();
    let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
    for f in &parents {
        let v = &source.faces[f].vertices;
        for i in 0..3 {
            *incidence.entry(key([v[i], v[(i + 1) % 3]])).or_default() += 1;
        }
    }
    for (e, count) in &incidence {
        if *count == 1 {
            for v in e {
                if b.mesh.vertices[v] != source.vertices[v] {
                    return Err(unsupported(
                        "grade must pin selected terrain boundary coordinates",
                    ));
                }
            }
        }
    }
    let polygons = fragments
        .iter()
        .map(|f| boundary(&f.polygon, &b.nodes))
        .collect::<Vec<_>>();
    let mut by_parent = BTreeMap::<usize, usize>::new();
    for f in &fragments {
        *by_parent.entry(f.parent).or_default() += 1;
    }
    let mut roles: [Vec<FaceId>; 3] = Default::default();
    let mut provenance = BTreeMap::new();
    let mut retired = BTreeSet::new();
    for (f, poly) in fragments.iter().zip(polygons) {
        let parent = parents[f.parent];
        if by_parent[&f.parent] == 1
            && poly.len() == 3
            && poly
                .iter()
                .all(|xy| source.faces[&parent].vertices.contains(&b.nodes[xy].id))
        {
            roles[f.role].push(parent);
            continue;
        }
        retired.insert(parent);
        if rational_area(&poly).to_f64().is_none_or(|a| a <= 1e-12) {
            return Err(unsupported("grade clipping creates a grazing fragment"));
        }
        let count = poly.len();
        let mut points = poly;
        let indices = if count == 3 {
            vec![[0, 1, 2]]
        } else {
            let center = std::array::from_fn(|k| {
                points.iter().map(|v| v[k].clone()).sum::<Rational>()
                    / Rational::from_integer(count.into())
            });
            b.node(center.clone(), rational_height(&center, ts[f.parent]), None)?;
            points.push(center);
            (0..count).map(|i| [count, i, (i + 1) % count]).collect()
        };
        for ix in indices {
            let id = add_face(
                &mut b.mesh,
                ix.map(|i| b.nodes[&points[i]].id).to_vec(),
                vec![[0.; 2]; 3],
                source.faces[&parent].material,
            )?;
            let ws = ix
                .map(|i| weights(&points[i], ts[f.parent]))
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            copy_corners(source, &mut b.mesh, parent, id, &ws);
            roles[f.role].push(id);
            provenance.insert(id, vec![parent]);
        }
        if roles.iter().map(Vec::len).sum::<usize>() > 16384 {
            return Err(unsupported("grade exceeds 16384 replacement triangles"));
        }
    }
    // Preserve the original native triangulation of every conformed neighbor.
    // In particular, a quad's two corner fields need not be one affine chart.
    let native = triangulate(source)?;
    for (&parent, face) in &source.faces {
        if selected.contains(&parent) {
            continue;
        }
        let affected = face.boundary_corner_pairs()?.iter().any(|&(a, c)| {
            if incidence.get(&key([face.vertices[a], face.vertices[c]])) != Some(&1) {
                return false;
            }
            let pa = xyz(source.vertices[&face.vertices[a]]);
            let pb = xyz(source.vertices[&face.vertices[c]]);
            b.nodes.iter().any(|(xy, n)| {
                segment_parameter(&[xy[0].clone(), xy[1].clone(), n.z.clone()], &pa, &pb).is_some()
            })
        });
        if !affected {
            continue;
        }
        if !face.hole_starts.is_empty() {
            return Err(unsupported(
                "grade cannot conform an affected neighboring holed face",
            ));
        }
        let len = face.vertices.len();
        for (slot, triangle) in native.mesh.triangles.iter().enumerate() {
            if native.triangle_faces[slot] != parent {
                continue;
            }
            let original = triangle.map(|v| native.vertex_ids[v as usize]);
            let mut ring = Vec::<(VertexId, Vec<f64>)>::new();
            for i in 0..3 {
                let a = original[i];
                let c = original[(i + 1) % 3];
                let ai = face.vertices.iter().position(|&v| v == a).unwrap();
                let ci = face.vertices.iter().position(|&v| v == c).unwrap();
                let mut w = vec![0.; len];
                w[ai] = 1.;
                ring.push((a, w));
                let pa = xyz(source.vertices[&a]);
                let pc = xyz(source.vertices[&c]);
                let mut middle = b
                    .nodes
                    .iter()
                    .filter_map(|(xy, node)| {
                        if node.id == a || node.id == c {
                            return None;
                        }
                        segment_parameter(&[xy[0].clone(), xy[1].clone(), node.z.clone()], &pa, &pc)
                            .map(|t| (t, node.id))
                    })
                    .collect::<Vec<_>>();
                middle.sort_by(|a, b| a.0.cmp(&b.0));
                for (t, id) in middle {
                    let t = t.to_f64().unwrap();
                    let mut w = vec![0.; len];
                    w[ai] = 1. - t;
                    w[ci] = t;
                    ring.push((id, w));
                }
            }
            if ring.len() == 3 {
                let id = add_face(
                    &mut b.mesh,
                    ring.iter().map(|(v, _)| *v).collect(),
                    vec![[0.; 2]; 3],
                    face.material,
                )?;
                generic_corners(
                    source,
                    &mut b.mesh,
                    parent,
                    id,
                    &ring.iter().map(|(_, w)| w.clone()).collect::<Vec<_>>(),
                );
                provenance.insert(id, vec![parent]);
            } else {
                let center = std::array::from_fn(|k| {
                    ring.iter()
                        .map(|(v, _)| f64::from(b.mesh.vertices[v][k]))
                        .sum::<f64>()
                        / ring.len() as f64
                });
                let center = add_vertex(&mut b.mesh, center.map(|v| v as f32))?;
                let cw = (0..len)
                    .map(|i| ring.iter().map(|(_, w)| w[i]).sum::<f64>() / ring.len() as f64)
                    .collect::<Vec<_>>();
                for i in 0..ring.len() {
                    let j = (i + 1) % ring.len();
                    let id = add_face(
                        &mut b.mesh,
                        vec![center, ring[i].0, ring[j].0],
                        vec![[0.; 2]; 3],
                        face.material,
                    )?;
                    generic_corners(
                        source,
                        &mut b.mesh,
                        parent,
                        id,
                        &[cw.clone(), ring[i].1.clone(), ring[j].1.clone()],
                    );
                    provenance.insert(id, vec![parent]);
                }
            }
        }
        retired.insert(parent);
    }
    for id in &retired {
        b.mesh.faces.remove(id);
        b.mesh.game_attributes.uv1.remove(id);
        b.mesh.game_attributes.colors.remove(id);
    }
    if b.mesh
        .faces
        .keys()
        .filter(|f| !source.faces.contains_key(f))
        .count()
        > 16384
        || b.mesh
            .vertices
            .keys()
            .filter(|v| !source.vertices.contains_key(v))
            .count()
            > 8192
    {
        return Err(unsupported(
            "grade exceeds 16384 generated faces or 8192 generated vertices",
        ));
    }
    rebuild_edges(&mut b.mesh)?;
    // Split seam/crease segments inherit the original authored edge channels.
    for edge in b.mesh.edges.values_mut() {
        if source.edges.values().any(|e| e.vertices == edge.vertices) {
            continue;
        }
        let ps = edge.vertices.map(|id| {
            b.nodes
                .iter()
                .find_map(|(p, n)| (n.id == id).then_some(p.clone()))
        });
        if let [Some(a), Some(c)] = ps {
            for old in source
                .edges
                .values()
                .filter(|e| incidence.contains_key(&key(e.vertices)))
            {
                let q = old.vertices.map(|v| source.vertices[&v]);
                let qa = rational_polygon(&[
                    [f64::from(q[0][0]), f64::from(q[0][1])],
                    [f64::from(q[1][0]), f64::from(q[1][1])],
                ]);
                if qa[0] != qa[1] && between(&a, &qa[0], &qa[1]) && between(&c, &qa[0], &qa[1]) {
                    edge.seam = old.seam;
                    edge.crease = old.crease;
                    break;
                }
            }
        }
    }
    let all = roles.iter().flatten().copied().collect();
    detail_plan::finish(
        source,
        b.mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("pad".into(), roles[0].clone()),
            ("transition".into(), roles[1].clone()),
            ("outside".into(), roles[2].clone()),
        ]),
        provenance,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PolyMesh, Vec<FaceId>) {
        let p = game::plan(
            &PolyMesh::default(),
            &game::GameOperation::Create {
                surface: game::Surface::Heightfield {
                    size: [8., 8.],
                    divisions: [2, 2],
                    heights: vec![0.; 9],
                    diagonal: game::HeightfieldDiagonal::SouthwestNortheast,
                    base: Some(-1.),
                },
                origin: [0.; 3],
                material: 7,
            },
        )
        .unwrap();
        let faces = p.output_roles["top"].clone();
        let mut m = p.topology;
        for &id in &faces {
            let v = m.faces[&id].vertices.clone();
            let uv = v
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [p[0], p[1]]
                })
                .collect::<Vec<_>>();
            let f = m.faces.get_mut(&id).unwrap();
            f.corner_uvs = uv.clone();
            f.shading = FaceShading::Smooth;
            m.game_attributes
                .uv1
                .insert(id, uv.iter().map(|p| [p[0] * 2., p[1] * 3.]).collect());
            m.game_attributes.colors.insert(
                id,
                uv.iter()
                    .map(|p| [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.5, 1.])
                    .collect(),
            );
        }
        for e in m.edges.values_mut() {
            if e.vertices.iter().all(|v| m.vertices[v][2] == 0.) {
                e.seam = true;
                e.crease = 0.75;
            } else {
                e.crease = 0.25;
            }
        }
        (m, faces)
    }
    fn params() -> TerrainGradeParams {
        TerrainGradeParams {
            footprint: vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
            transition: vec![[-1.5, -1.5], [1.5, -1.5], [1.5, 1.5], [-1.5, 1.5]],
            plane: [0.25, 0., 0.],
            max_displacement: 1.,
        }
    }
    #[test]
    fn exact_cut_pad_closes_coarse_cells_and_preserves_fields() {
        let (source, faces) = fixture();
        let out = plan(&source, &faces, &params()).unwrap();
        assert!(!out.output_roles["pad"].is_empty());
        for (v, p) in &source.vertices {
            if p[0].abs() >= 1.5 || p[1].abs() >= 1.5 || p[2] < 0. {
                assert_eq!(&out.topology.vertices[v], p);
            }
        }
        let mut area = 0.;
        for f in &out.output_roles["pad"] {
            let face = &out.topology.faces[f];
            let p = face
                .vertices
                .iter()
                .map(|v| out.topology.vertices[v])
                .collect::<Vec<_>>();
            assert!(p.iter().all(|v| v[2] == 0.25));
            area += terrain_strip::area(
                &p.iter()
                    .map(|v| [f64::from(v[0]), f64::from(v[1])])
                    .collect::<Vec<_>>(),
            );
        }
        assert!((area - 1.).abs() < 1e-7);
        for f in &out.output_roles["faces"] {
            let face = &out.topology.faces[f];
            assert_eq!(face.material, 7);
            assert_eq!(face.shading, FaceShading::Smooth);
            for (i, v) in face.vertices.iter().enumerate() {
                let p = out.topology.vertices[v];
                assert!((face.corner_uvs[i][0] - p[0]).abs() < 1e-6);
                assert!((face.corner_uvs[i][1] - p[1]).abs() < 1e-6);
                let uv = out.topology.game_attributes.uv1[f][i];
                assert!((uv[0] - 2. * p[0]).abs() < 1e-6);
                assert!((uv[1] - 3. * p[1]).abs() < 1e-6);
                let color = out.topology.game_attributes.colors[f][i];
                assert!((color[0] - (p[0] + 4.) / 8.).abs() < 1e-6);
                assert!((color[1] - (p[1] + 4.) / 8.).abs() < 1e-6);
            }
        }
        let mut counts = BTreeMap::<[VertexId; 2], usize>::new();
        for face in out.topology.faces.values() {
            for (a, b) in face.boundary_corner_pairs().unwrap() {
                *counts
                    .entry(key([face.vertices[a], face.vertices[b]]))
                    .or_default() += 1;
            }
        }
        assert!(counts.values().all(|&n| n == 2));
        for e in out.topology.edges.values() {
            let p = e.vertices.map(|v| out.topology.vertices[&v]);
            if p.iter().all(|v| v[2] >= 0.) && p[0][0] == p[0][1] && p[1][0] == p[1][1] {
                assert!(e.seam);
                assert_eq!(e.crease, 0.75);
            }
        }
    }
    #[test]
    fn sloped_pad_vertices_and_centroids_match_authored_plane() {
        let (source, faces) = fixture();
        let mut p = params();
        p.plane = [0.25, 0.125, 0.25];
        let out = plan(&source, &faces, &p).unwrap();
        for id in &out.output_roles["pad"] {
            let points = out.topology.faces[id]
                .vertices
                .iter()
                .map(|v| out.topology.vertices[v].map(f64::from))
                .collect::<Vec<_>>();
            let center = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / 3.);
            for q in points.into_iter().chain(std::iter::once(center)) {
                assert!((q[2] - (0.25 + 0.125 * q[0] + 0.25 * q[1])).abs() < 1e-6);
            }
        }
        // The selected source boundary remains bit-identical on the closed fixture.
        for (id, q) in &source.vertices {
            if q[0].abs() == 4. || q[1].abs() == 4. || q[2] == -1. {
                assert_eq!(out.topology.vertices[id], *q);
            }
        }
    }
    #[test]
    fn neighboring_quad_keeps_piecewise_fields_across_native_diagonal() {
        let (mut source, faces) = fixture();
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        for (&id, face) in &mut source.faces {
            if face.vertices.len() != 4 {
                continue;
            }
            face.corner_uvs = vec![[0., 0.], [3., 0.], [0., 2.], [1., 1.]];
            source
                .game_attributes
                .uv1
                .insert(id, vec![[0.1, 0.2], [0.4, 0.9], [0.6, 0.3], [0.8, 0.7]]);
            source.game_attributes.colors.insert(
                id,
                vec![
                    [0.2, 0.1, 0.4, 1.],
                    [0.8, 0.3, 0.5, 1.],
                    [0.4, 0.9, 0.6, 1.],
                    [0.1, 0.2, 0.8, 1.],
                ],
            );
        }
        let native = triangulate(&source).unwrap();
        let out = plan(&source, &faces, &params()).unwrap();
        let mut checked = 0;
        for (&id, parents) in &out.provenance {
            if parents.len() != 1
                || selected.contains(&parents[0])
                || source.faces[&parents[0]].vertices.len() != 4
                || source.faces.contains_key(&id)
            {
                continue;
            }
            let parent = parents[0];
            let before = &source.faces[&parent];
            let after = &out.topology.faces[&id];
            for (corner, v) in after.vertices.iter().enumerate() {
                let p = out.topology.vertices[v].map(f64::from);
                let (indices, w) = native
                    .mesh
                    .triangles
                    .iter()
                    .enumerate()
                    .filter(|(slot, _)| native.triangle_faces[*slot] == parent)
                    .find_map(|(_, tri)| {
                        let ids = tri.map(|v| native.vertex_ids[v as usize]);
                        let q = ids.map(|v| source.vertices[&v].map(f64::from));
                        let diff = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|i| a[i] - b[i]);
                        let a = diff(q[1], q[0]);
                        let b = diff(q[2], q[0]);
                        let c = diff(p, q[0]);
                        let d = dot(a, a) * dot(b, b) - dot(a, b) * dot(a, b);
                        let u = (dot(c, a) * dot(b, b) - dot(c, b) * dot(a, b)) / d;
                        let v = (dot(c, b) * dot(a, a) - dot(c, a) * dot(a, b)) / d;
                        let w = [1. - u - v, u, v];
                        w.iter().all(|x| *x >= -1e-6).then(|| {
                            (
                                ids.map(|v| {
                                    before.vertices.iter().position(|id| *id == v).unwrap()
                                }),
                                w,
                            )
                        })
                    })
                    .unwrap();
                for (old, new) in [
                    (&before.corner_uvs, &after.corner_uvs),
                    (
                        &source.game_attributes.uv1[&parent],
                        &out.topology.game_attributes.uv1[&id],
                    ),
                ] {
                    for k in 0..2 {
                        let expected = (0..3)
                            .map(|i| f64::from(old[indices[i]][k]) * w[i])
                            .sum::<f64>();
                        assert!((f64::from(new[corner][k]) - expected).abs() < 2e-6);
                    }
                }
                for k in 0..4 {
                    let expected = (0..3)
                        .map(|i| {
                            f64::from(source.game_attributes.colors[&parent][indices[i]][k]) * w[i]
                        })
                        .sum::<f64>();
                    assert!(
                        (f64::from(out.topology.game_attributes.colors[&id][corner][k]) - expected)
                            .abs()
                            < 2e-6
                    );
                }
                checked += 1;
            }
        }
        assert!(
            checked > 0,
            "coarse grade must conform a nonselected wall quad"
        );
    }
    #[test]
    fn valid_named_holed_neighbor_rejects_without_losing_metadata() {
        let (mut source, faces) = fixture();
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        source.faces.retain(|id, _| selected.contains(id));
        source
            .game_attributes
            .uv1
            .retain(|id, _| selected.contains(id));
        source
            .game_attributes
            .colors
            .retain(|id, _| selected.contains(id));
        prune(&mut source);
        rebuild_edges(&mut source).unwrap();
        let witness = plan(&source, &faces, &params()).unwrap();
        assert!(
            witness
                .topology
                .vertices
                .iter()
                .any(|(id, p)| *p == [-4., -1.5, 0.] && !source.vertices.contains_key(id)),
            "selected west-south boundary must actually be split"
        );
        let shared = |p: [f32; 3]| {
            source
                .vertices
                .iter()
                .find_map(|(&id, q)| (*q == p).then_some(id))
                .unwrap()
        };
        let a = shared([-4., -4., 0.]);
        let b = shared([-4., 0., 0.]);
        let left_bottom = add_vertex(&mut source, [-8., -4., 0.]).unwrap();
        let left_top = add_vertex(&mut source, [-8., 0., 0.]).unwrap();
        let mut vertices = vec![left_bottom, a, b, left_top];
        for p in [
            [-7., -3., 0.],
            [-7., -1., 0.],
            [-5., -1., 0.],
            [-5., -3., 0.],
        ] {
            vertices.push(add_vertex(&mut source, p).unwrap());
        }
        let id = add_face(&mut source, vertices, vec![[0.; 2]; 8], 91).unwrap();
        let face = source.faces.get_mut(&id).unwrap();
        face.hole_starts = vec![4];
        face.hole_names = vec!["named_neighbor_cutout".into()];
        rebuild_edges(&mut source).unwrap();
        // The open terrain and exterior holed face share one real edge with
        // opposite winding. There are no unwelded contacts or overlapping areas.
        validate(&source).unwrap();
        let original = source.clone();
        let error = match plan(&source, &faces, &params()) {
            Ok(_) => panic!("affected named-hole neighbor must reject"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("affected neighboring holed face")
        );
        assert_eq!(source, original);
    }
    #[test]
    fn unwelded_coincident_body_rejects_before_grading() {
        let (mut source, faces) = fixture();
        let vertices = [[-4., 0., 0.], [-4., 4., 0.], [-5., 2., -0.5]]
            .map(|p| add_vertex(&mut source, p).unwrap());
        let face = add_face(
            &mut source,
            vertices.to_vec(),
            vec![[0., 0.], [2., 0.], [0., 3.]],
            43,
        )
        .unwrap();
        rebuild_edges(&mut source).unwrap();
        assert!(source.faces.contains_key(&face));
        // This contact is deliberately unreachable as a published source: the
        // original global contact guard rejects it before grading can conform it.
        assert!(validate(&source).is_err());
        assert!(plan(&source, &faces, &params()).is_err());
    }
    #[test]
    fn represented_displacement_bound_is_not_rounded_up() {
        let (source, faces) = fixture();
        let mut p = params();
        p.plane = [0.1, 0., 0.];
        p.max_displacement = 0.1;
        assert!(plan(&source, &faces, &p).is_err());
    }
    #[test]
    fn remote_holed_body_unchanged_and_rejections_atomic() {
        let (mut source, faces) = fixture();
        let mut v = Vec::new();
        for xy in [
            [10., 10.],
            [14., 10.],
            [14., 14.],
            [10., 14.],
            [11., 11.],
            [11., 13.],
            [13., 13.],
            [13., 11.],
        ] {
            v.push(add_vertex(&mut source, [xy[0], xy[1], 3.]).unwrap());
        }
        let id = add_face(&mut source, v, vec![[0.; 2]; 8], 91).unwrap();
        let f = source.faces.get_mut(&id).unwrap();
        f.hole_starts = vec![4];
        f.hole_names = vec!["remote".into()];
        source
            .game_attributes
            .uv1
            .insert(id, vec![[0.125, 0.375]; 8]);
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.4, 0.6, 0.8, 1.]; 8]);
        rebuild_edges(&mut source).unwrap();
        let out = plan(&source, &faces, &params()).unwrap();
        assert_eq!(out.topology.faces[&id], source.faces[&id]);
        assert_eq!(
            out.topology.game_attributes.uv1[&id],
            source.game_attributes.uv1[&id]
        );
        assert_eq!(
            out.topology.game_attributes.colors[&id],
            source.game_attributes.colors[&id]
        );
        let mut p = params();
        p.max_displacement = 0.01;
        assert!(plan(&source, &faces, &p).is_err());
        p = params();
        p.transition[0] = [-9., -9.];
        assert!(plan(&source, &faces, &p).is_err());
        p = params();
        p.footprint.swap(1, 2);
        assert!(plan(&source, &faces, &p).is_err());
    }
}
