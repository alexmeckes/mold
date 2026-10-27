//! Independent closed footprint solids over exact clipped represented terrain.
use super::*;
use crate::terrain_strip::{
    Rational, RationalPoint, exact_polygons, orient, rational_area, rational_cross,
    rational_height, rational_polygon,
};
use num_traits::{ToPrimitive, Zero};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainFootprintParams {
    pub footprint: Vec<[f64; 2]>,
    /// z = z0 + dx*x + dy*y, before the construction offset.
    pub top_plane: [f64; 3],
    /// Both skins are shifted by this amount; assembly may undo it afterward.
    pub vertical_offset: f64,
    pub material: u32,
}

pub(crate) fn polygon_triangles(p: &[[f64; 2]], max: usize) -> Result<Vec<[usize; 3]>, ModelError> {
    if !(3..=max).contains(&p.len()) || p.iter().flatten().any(|x| !x.is_finite()) {
        return Err(invalid(
            "footprint requires a bounded finite simple CCW polygon",
        ));
    }
    let on = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        orient(a, b, c) == 0 && (0..2).all(|i| c[i] >= a[i].min(b[i]) && c[i] <= a[i].max(b[i]))
    };
    for i in 0..p.len() {
        if orient(p[i], p[(i + 1) % p.len()], p[(i + 2) % p.len()]) == 0 {
            return Err(unsupported(
                "footprint has a grazing or repeated boundary corner",
            ));
        }
        for j in 0..i {
            if (j + 1) % p.len() == i || (i + 1) % p.len() == j {
                continue;
            }
            let [a, b, c, d] = [p[i], p[(i + 1) % p.len()], p[j], p[(j + 1) % p.len()]];
            if on(a, b, c)
                || on(a, b, d)
                || on(c, d, a)
                || on(c, d, b)
                || (orient(a, b, c) * orient(a, b, d) < 0 && orient(c, d, a) * orient(c, d, b) < 0)
            {
                return Err(unsupported("footprint boundary self intersects or touches"));
            }
        }
    }
    if rational_area(&rational_polygon(p)) <= Rational::zero() {
        return Err(unsupported("footprint must have positive CCW area"));
    }
    let mut ring = (0..p.len()).collect::<Vec<_>>();
    let mut out = Vec::new();
    while ring.len() > 3 {
        let ear = (0..ring.len())
            .find(|&k| {
                let [a, b, c] = [
                    ring[(k + ring.len() - 1) % ring.len()],
                    ring[k],
                    ring[(k + 1) % ring.len()],
                ];
                orient(p[a], p[b], p[c]) > 0
                    && !ring.iter().any(|&v| {
                        v != a
                            && v != b
                            && v != c
                            && orient(p[a], p[b], p[v]) >= 0
                            && orient(p[b], p[c], p[v]) >= 0
                            && orient(p[c], p[a], p[v]) >= 0
                    })
            })
            .ok_or_else(|| unsupported("footprint cannot be triangulated without grazing"))?;
        out.push([
            ring[(ear + ring.len() - 1) % ring.len()],
            ring[ear],
            ring[(ear + 1) % ring.len()],
        ]);
        ring.remove(ear);
    }
    out.push([ring[0], ring[1], ring[2]]);
    Ok(out)
}

type TerrainTriangles = (Vec<FaceId>, Vec<[[f64; 3]; 3]>);

pub(crate) fn triangles(
    source: &PolyMesh,
    faces: &[FaceId],
) -> Result<TerrainTriangles, ModelError> {
    terrain_strip::terrain(source, faces)?;
    let mut ids = faces.to_vec();
    ids.sort();
    if ids
        .iter()
        .any(|f| source.faces[f].vertices.len() != 3 || !source.faces[f].hole_starts.is_empty())
    {
        return Err(unsupported(
            "terrain site operations require selected triangle faces",
        ));
    }
    let ts = ids
        .iter()
        .map(|f| {
            let v = &source.faces[f].vertices;
            std::array::from_fn(|i| source.vertices[&v[i]].map(f64::from))
        })
        .collect();
    Ok((ids, ts))
}

pub(crate) fn plane_height(p: &RationalPoint, plane: [f64; 3]) -> Rational {
    let [a, b, c] = plane.map(|x| Rational::from_float(x).expect("finite plane"));
    a + b * &p[0] + c * &p[1]
}

pub(crate) fn weights(p: &RationalPoint, t: [[f64; 3]; 3]) -> Result<[f64; 3], ModelError> {
    let q = rational_polygon(&t.map(|v| [v[0], v[1]]));
    let d = rational_cross(&q[0], &q[1], &q[2]);
    if d <= Rational::zero() {
        return Err(unsupported("attribute parent triangle is grazing"));
    }
    let b = rational_cross(&q[0], p, &q[2]) / &d;
    let c = rational_cross(&q[0], &q[1], p) / d;
    let values = [Rational::from_integer(1.into()) - &b - &c, b, c];
    let mut out = [0.; 3];
    for i in 0..3 {
        if values[i] < Rational::zero() || values[i] > Rational::from_integer(1.into()) {
            return Err(unsupported("attribute sample leaves source triangle"));
        }
        out[i] = values[i]
            .to_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| unsupported("attribute interpolation is not finite"))?;
    }
    Ok(out)
}

pub(crate) fn copy_corners(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    parent: FaceId,
    id: FaceId,
    ws: &[[f64; 3]],
) {
    let template = &source.faces[&parent];
    let interp2 = |a: &[[f32; 2]], w: [f64; 3]| {
        std::array::from_fn(|k| (0..3).map(|i| f64::from(a[i][k]) * w[i]).sum::<f64>() as f32)
    };
    let interp4 = |a: &[[f32; 4]], w: [f64; 3]| {
        std::array::from_fn(|k| (0..3).map(|i| f64::from(a[i][k]) * w[i]).sum::<f64>() as f32)
    };
    let f = mesh.faces.get_mut(&id).unwrap();
    f.shading = template.shading;
    f.corner_uvs = ws
        .iter()
        .map(|&w| interp2(&template.corner_uvs, w))
        .collect();
    if let Some(a) = source.game_attributes.uv1.get(&parent) {
        mesh.game_attributes
            .uv1
            .insert(id, ws.iter().map(|&w| interp2(a, w)).collect());
    }
    if let Some(a) = source.game_attributes.colors.get(&parent) {
        mesh.game_attributes
            .colors
            .insert(id, ws.iter().map(|&w| interp4(a, w)).collect());
    }
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainFootprintParams,
) -> Result<OperationPlan, ModelError> {
    if p.top_plane.iter().any(|x| !x.is_finite()) || !p.vertical_offset.is_finite() {
        return Err(invalid(
            "footprint plane and construction offset must be finite",
        ));
    }
    let ears = polygon_triangles(&p.footprint, 32)?;
    let (parents, ts) = triangles(source, faces)?;
    let mut mesh = source.clone();
    let mut vertices = BTreeMap::<RationalPoint, (VertexId, VertexId, Rational)>::new();
    let mut represented = BTreeMap::<[u32; 2], RationalPoint>::new();
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    let offset = Rational::from_float(p.vertical_offset).unwrap();
    for ear in ears {
        let q = ear.map(|i| p.footprint[i]);
        let polygons = exact_polygons(&q, &ts)
            .ok_or_else(|| unsupported("footprint is not completely covered by terrain"))?;
        for (index, mut poly) in polygons {
            if poly.len() < 3 || rational_area(&poly).to_f64().is_none_or(|a| a <= 1e-12) {
                return Err(unsupported(
                    "footprint clipping creates a grazing terrain fragment",
                ));
            }
            let count = poly.len();
            let center = std::array::from_fn(|k| {
                poly.iter().map(|v| v[k].clone()).sum::<Rational>()
                    / Rational::from_integer(count.into())
            });
            poly.push(center);
            let mut pairs = Vec::new();
            for xy in &poly {
                let terrain = rational_height(xy, ts[index]);
                let z = plane_height(xy, p.top_plane);
                if z <= terrain {
                    return Err(unsupported(
                        "footprint top plane must be strictly above terrain everywhere",
                    ));
                }
                let (a, b) = if let Some((a, b, old)) = vertices.get(xy) {
                    if old != &terrain {
                        return Err(unsupported(
                            "footprint terrain has inconsistent shared height",
                        ));
                    }
                    (*a, *b)
                } else {
                    let x = xy.clone().map(|r| r.to_f64().unwrap() as f32);
                    if x.iter().any(|v| !v.is_finite()) {
                        return Err(unsupported("footprint XY is not representable"));
                    }
                    let key = x.map(f32::to_bits);
                    if represented.get(&key).is_some_and(|old| old != xy) {
                        return Err(unsupported(
                            "distinct authored footprint vertices collapse at represented boundary",
                        ));
                    }
                    represented.insert(key, xy.clone());
                    let high = (&z + &offset)
                        .to_f64()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| {
                            unsupported("footprint top exceeds represented coordinates")
                        })? as f32;
                    let low = (&terrain + &offset)
                        .to_f64()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| {
                            unsupported("footprint bottom exceeds represented coordinates")
                        })? as f32;
                    if !high.is_finite() || !low.is_finite() || high <= low {
                        return Err(unsupported(
                            "footprint height collapses at represented boundary",
                        ));
                    }
                    let a = add_vertex(&mut mesh, [x[0], x[1], high])?;
                    let b = add_vertex(&mut mesh, [x[0], x[1], low])?;
                    vertices.insert(xy.clone(), (a, b, terrain));
                    (a, b)
                };
                pairs.push((a, b));
            }
            for i in 0..count {
                let indices = [count, i, (i + 1) % count];
                let ws = indices
                    .map(|i| weights(&poly[i], ts[index]))
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()?;
                let a = add_face(
                    &mut mesh,
                    indices.map(|i| pairs[i].0).to_vec(),
                    vec![[0.; 2]; 3],
                    p.material,
                )?;
                copy_corners(source, &mut mesh, parents[index], a, &ws);
                top.push(a);
                let indices = [count, (i + 1) % count, i];
                let ws = indices
                    .map(|i| weights(&poly[i], ts[index]))
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()?;
                let b = add_face(
                    &mut mesh,
                    indices.map(|i| pairs[i].1).to_vec(),
                    vec![[0.; 2]; 3],
                    p.material,
                )?;
                copy_corners(source, &mut mesh, parents[index], b, &ws);
                bottom.push(b);
            }
            if top.len() > 16384 {
                return Err(unsupported("footprint exceeds 16384 skin triangles"));
            }
        }
    }
    terrain_strip::audit_top_disk(&mesh, &top)?;
    let lower = vertices
        .values()
        .map(|&(a, b, _)| (a, b))
        .collect::<BTreeMap<_, _>>();
    let mut boundary = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for f in &top {
        let v = &mesh.faces[f].vertices;
        for i in 0..3 {
            let e = [v[i], v[(i + 1) % 3]];
            boundary.entry(key(e)).or_default().push(e);
        }
    }
    let mut sides = Vec::new();
    for es in boundary.values() {
        if es.len() == 1 {
            let [a, b] = es[0];
            sides.push(add_face(
                &mut mesh,
                vec![b, a, lower[&a], lower[&b]],
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                p.material,
            )?);
        }
    }
    if top.len() + bottom.len() + sides.len() > 32768 {
        return Err(unsupported("footprint exceeds 32768 generated faces"));
    }
    rebuild_edges(&mut mesh)?;
    let all = top.iter().chain(&bottom).chain(&sides).copied().collect();
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("top".into(), top),
            ("bottom".into(), bottom),
            ("sides".into(), sides),
        ]),
        BTreeMap::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ridge() -> PolyMesh {
        let mut m = PolyMesh::default();
        let mut rows = Vec::new();
        for x in [-2., 0., 2.] {
            rows.push(
                [-2., 2.]
                    .map(|y| add_vertex(&mut m, [x, y, if x == 0. { 1. } else { 0. }]).unwrap()),
            );
        }
        for i in 0..2 {
            let [a, b] = rows[i];
            let [c, d] = rows[i + 1];
            for v in [vec![a, c, d], vec![a, d, b]] {
                add_face(&mut m, v, vec![[0.; 2]; 3], 7).unwrap();
            }
        }
        rebuild_edges(&mut m).unwrap();
        for (&id, face) in &mut m.faces {
            face.shading = FaceShading::Smooth;
            face.corner_uvs = face
                .vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [p[0], p[1]]
                })
                .collect();
            m.game_attributes.uv1.insert(
                id,
                face.corner_uvs
                    .iter()
                    .map(|p| [2. * p[0], 3. * p[1]])
                    .collect(),
            );
            m.game_attributes.colors.insert(
                id,
                face.corner_uvs
                    .iter()
                    .map(|p| [(p[0] + 2.) / 4., (p[1] + 2.) / 4., 0.5, 1.])
                    .collect(),
            );
        }
        for edge in m.edges.values_mut() {
            edge.seam = true;
            edge.crease = 0.625;
        }
        m
    }
    fn params() -> TerrainFootprintParams {
        TerrainFootprintParams {
            footprint: vec![
                [-1.5, -1.5],
                [1.5, -1.5],
                [1.5, 1.5],
                [0.5, 1.5],
                [0.5, 0.5],
                [-1.5, 0.5],
            ],
            top_plane: [2., 0., 0.],
            vertical_offset: 3.,
            material: 3,
        }
    }
    fn volume(m: &PolyMesh, faces: &[FaceId]) -> f64 {
        faces
            .iter()
            .map(|f| {
                let v = &m.faces[f].vertices;
                let a = m.vertices[&v[0]].map(f64::from);
                (1..v.len() - 1)
                    .map(|i| {
                        let b = m.vertices[&v[i]].map(f64::from);
                        let c = m.vertices[&v[i + 1]].map(f64::from);
                        dot(a, cross(b, c)) / 6.
                    })
                    .sum::<f64>()
            })
            .sum()
    }
    #[test]
    fn concave_footprint_clips_ridge_and_preserves_source() {
        let m = ridge();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        let p = params();
        let result = plan(&m, &faces, &p).unwrap();
        for (id, face) in &m.faces {
            assert_eq!(face, &result.topology.faces[id]);
        }
        for (id, pos) in &m.vertices {
            assert_eq!(pos, &result.topology.vertices[id]);
        }
        for (id, edge) in &m.edges {
            assert_eq!(edge, &result.topology.edges[id]);
        }
        for id in &result.output_roles["faces"] {
            assert!(
                result.provenance[id].is_empty(),
                "appended solid must not expand source selections"
            );
        }
        for id in result.output_roles["top"]
            .iter()
            .chain(&result.output_roles["bottom"])
        {
            let f = &result.topology.faces[id];
            assert_eq!(f.material, 3);
            assert_eq!(f.shading, FaceShading::Smooth);
            for (i, v) in f.vertices.iter().enumerate() {
                let p = result.topology.vertices[v];
                assert!((f.corner_uvs[i][0] - p[0]).abs() < 1e-6);
                assert!((f.corner_uvs[i][1] - p[1]).abs() < 1e-6);
                let uv = result.topology.game_attributes.uv1[id][i];
                assert!((uv[0] - 2. * p[0]).abs() < 1e-6);
                assert!((uv[1] - 3. * p[1]).abs() < 1e-6);
                let color = result.topology.game_attributes.colors[id][i];
                assert!((color[0] - (p[0] + 2.) / 4.).abs() < 1e-6);
                assert!((color[1] - (p[1] + 2.) / 4.).abs() < 1e-6);
            }
        }
        let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
        for f in &result.output_roles["faces"] {
            let face = &result.topology.faces[f];
            for (a, b) in face.boundary_corner_pairs().unwrap() {
                *incidence
                    .entry(key([face.vertices[a], face.vertices[b]]))
                    .or_default() += 1;
            }
        }
        assert!(incidence.values().all(|&n| n == 2));
        assert!(volume(&result.topology, &result.output_roles["faces"]) > 0.);
        // Footprint area is 7; integrate the triangular ridge 1-|x|/2 over
        // the 3x2 lower rectangle plus the 1x1 upper-right rectangle: 4.25.
        assert!(
            (volume(&result.topology, &result.output_roles["faces"]) - (14. - 4.25)).abs() < 1e-5
        );
        for f in &result.output_roles["top"] {
            for v in &result.topology.faces[f].vertices {
                assert_eq!(result.topology.vertices[v][2], 5.);
            }
        }
        for f in &result.output_roles["bottom"] {
            let pp = result.topology.faces[f]
                .vertices
                .iter()
                .map(|v| result.topology.vertices[v])
                .collect::<Vec<_>>();
            for p in pp
                .iter()
                .copied()
                .chain(std::iter::once(std::array::from_fn(|i| {
                    pp.iter().map(|p| p[i]).sum::<f32>() / 3.
                })))
            {
                assert!((p[2] - (4. - p[0].abs() / 2.)).abs() < 1e-6);
            }
        }
    }
    #[test]
    fn sloped_plane_volume_and_strict_rejections() {
        let m = ridge();
        let f = m.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params();
        p.footprint = vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
        p.top_plane = [2., 0.125, 0.25];
        let out = plan(&m, &f, &p).unwrap();
        assert!((volume(&out.topology, &out.output_roles["faces"]) - 5.).abs() < 1e-5);
        for bad in [
            vec![[-1., -1.], [1., 1.], [-1., 1.], [1., -1.]],
            vec![[-3., -1.], [1., -1.], [1., 1.], [-3., 1.]],
            vec![[-1., -1.], [0., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        ] {
            p.footprint = bad;
            assert!(plan(&m, &f, &p).is_err());
        }
        p = params();
        p.top_plane = [f64::MAX, f64::MAX, 0.];
        assert!(plan(&m, &f, &p).is_err());
        p = params();
        p.top_plane = [0., 0., 0.];
        assert!(plan(&m, &f, &p).is_err());
    }
}
