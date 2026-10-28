//! Bounded footprint-driven roof solids; XY plan, Z elevation.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoofStyle {
    Shed,
    Gable,
    Hip,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoofFootprint {
    Rectangle {
        min: [f64; 2],
        size: [f64; 2],
    },
    JoinedWings {
        min: [f64; 2],
        main_length: f64,
        main_depth: f64,
        wing_width: f64,
        wing_length: f64,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildingRoofParams {
    pub footprint: RoofFootprint,
    pub style: RoofStyle,
    pub eave_height: f64,
    pub pitch: f64,
    pub thickness: f64,
    pub overhang: f64,
    pub material: u32,
}
use crate::terrain_strip::Rational;
use num_traits::{ToPrimitive, Zero};
type P = [Rational; 2];
fn r(x: f64) -> Rational {
    Rational::from_float(x).expect("finite checked control")
}
fn pf(q: &P) -> [f64; 2] {
    q.clone().map(|x| x.to_f64().expect("bounded rational"))
}
fn split(poly: &[P], line: &[Rational; 3], sign: f64) -> Vec<P> {
    let value = |q: &P| (&line[0] * &q[0] + &line[1] * &q[1] + &line[2]) * r(sign);
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let a = &poly[i];
        let b = &poly[(i + 1) % poly.len()];
        let da = value(a);
        let db = value(b);
        if da >= Rational::zero() {
            out.push(a.clone());
        }
        if (&da * &db) < Rational::zero() {
            let t = &da / (&da - &db);
            out.push(std::array::from_fn(|k| &a[k] + &t * (&b[k] - &a[k])));
        }
    }
    out
}
fn area(p: &[P]) -> Rational {
    (0..p.len())
        .map(|i| &p[i][0] * &p[(i + 1) % p.len()][1] - &p[i][1] * &p[(i + 1) % p.len()][0])
        .sum()
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<P> {
    let x = r(x);
    let y = r(y);
    let w = r(w);
    let h = r(h);
    vec![
        [x.clone(), y.clone()],
        [&x + &w, y.clone()],
        [&x + &w, &y + &h],
        [x, &y + &h],
    ]
}

pub(crate) fn plan(source: &PolyMesh, p: &BuildingRoofParams) -> Result<OperationPlan, ModelError> {
    if ![p.eave_height, p.pitch, p.thickness, p.overhang]
        .iter()
        .all(|x| x.is_finite())
        || p.pitch <= 0.
        || p.thickness <= 0.
        || p.overhang < 0.
    {
        return Err(invalid(
            "roof needs finite elevation, positive pitch/thickness and nonnegative overhang",
        ));
    }
    let o = p.overhang;
    let (origin, w, d, b, l, joined) = match p.footprint {
        RoofFootprint::Rectangle { min, size } => {
            if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
                return Err(invalid("rectangle dimensions must be finite and positive"));
            }
            (
                [min[0] - o, min[1] - o],
                size[0] + 2. * o,
                size[1] + 2. * o,
                0.,
                0.,
                false,
            )
        }
        RoofFootprint::JoinedWings {
            min,
            main_length,
            main_depth,
            wing_width,
            wing_length,
        } => {
            if p.style != RoofStyle::Gable
                || main_length <= wing_width
                || wing_length <= main_depth
                || wing_width <= 0.
                || main_depth <= 0.
            {
                return Err(unsupported(
                    "joined roofs require gable style and two positive perpendicular wings with a genuine L notch",
                ));
            }
            (
                [min[0] - o, min[1] - o],
                main_length + 2. * o,
                main_depth + 2. * o,
                wing_width + 2. * o,
                wing_length + 2. * o,
                true,
            )
        }
    };
    if origin
        .iter()
        .chain([w, d, b, l].iter())
        .any(|x| !x.is_finite())
        || w <= 0.
        || d <= 0.
    {
        return Err(invalid(
            "roof footprint must have finite positive dimensions",
        ));
    }

    let height = |q: [f64; 2]| -> f64 {
        let main = q[1].min(d - q[1]);
        let rise = match p.style {
            RoofStyle::Shed => q[1],
            RoofStyle::Hip => q[0].min(w - q[0]).min(main),
            RoofStyle::Gable => {
                if joined {
                    let wing = q[0].min(b - q[0]);
                    if q[0] <= b && q[1] <= d {
                        main.max(wing)
                    } else if q[0] <= b {
                        wing
                    } else {
                        main
                    }
                } else {
                    main
                }
            }
        };
        p.eave_height + p.pitch * rise
    };
    let mut cells = if joined {
        vec![
            rect(0., 0., b, d),
            vec![[r(b), r(0.)], [r(w), r(0.)], [r(w), r(d)], [r(b), r(d)]],
            vec![[r(0.), r(d)], [r(b), r(d)], [r(b), r(l)], [r(0.), r(l)]],
        ]
    } else {
        vec![rect(0., 0., w, d)]
    };
    // A full common line arrangement makes every ridge/valley intersection explicit.
    let mut lines = vec![[r(0.), r(1.), -r(d) / r(2.)]];
    if joined {
        lines.extend([
            [r(1.), r(0.), -r(b) / r(2.)],
            [r(1.), -r(1.), r(0.)],
            [r(1.), r(1.), -r(d)],
            [r(1.), r(1.), -r(b)],
            [r(1.), -r(1.), r(d) - r(b)],
        ]);
    }
    if p.style == RoofStyle::Hip {
        lines.extend([
            [r(1.), r(0.), -r(w) / r(2.)],
            [r(1.), -r(1.), r(0.)],
            [r(1.), r(1.), -r(d)],
            [r(1.), r(1.), -r(w)],
            [r(1.), -r(1.), r(d) - r(w)],
        ]);
    }
    for line in lines {
        let mut next = Vec::new();
        for cell in cells {
            for sign in [-1., 1.] {
                let q = split(&cell, &line, sign);
                if q.len() >= 3 && area(&q) > Rational::zero() {
                    next.push(q);
                }
            }
        }
        cells = next;
    }
    let mut points = Vec::<P>::new();
    let mut rings = Vec::new();
    for cell in cells {
        let mut ring = Vec::new();
        for q in cell {
            let idx = points.iter().position(|a| *a == q).unwrap_or_else(|| {
                points.push(q);
                points.len() - 1
            });
            if ring.last() != Some(&idx) {
                ring.push(idx);
            }
        }
        if ring.first() == ring.last() {
            ring.pop();
        }
        rings.push(ring);
    }
    // Insert all collinear arrangement endpoints, including across the L partition.
    for ring in &mut rings {
        let old = ring.clone();
        ring.clear();
        for i in 0..old.len() {
            let a = &points[old[i]];
            let bq = &points[old[(i + 1) % old.len()]];
            let v = [&bq[0] - &a[0], &bq[1] - &a[1]];
            let len = &v[0] * &v[0] + &v[1] * &v[1];
            let mut on = points
                .iter()
                .enumerate()
                .filter_map(|(j, q)| {
                    let t = ((&q[0] - &a[0]) * &v[0] + (&q[1] - &a[1]) * &v[1]) / &len;
                    let cross = (&q[0] - &a[0]) * &v[1] - (&q[1] - &a[1]) * &v[0];
                    (t >= Rational::zero() && t < r(1.) && cross.is_zero()).then_some((t, j))
                })
                .collect::<Vec<_>>();
            on.sort_by(|a, b| a.0.cmp(&b.0));
            ring.extend(on.into_iter().map(|x| x.1));
        }
    }
    let gradient = |q: &P| -> [i32; 2] {
        let main = if q[1] <= r(d) / r(2.) {
            (q[1].clone(), [0, 1])
        } else {
            (r(d) - &q[1], [0, -1])
        };
        match p.style {
            RoofStyle::Shed => [0, 1],
            RoofStyle::Gable => {
                if joined && q[0] <= r(b) {
                    let wing = if q[0] <= r(b) / r(2.) {
                        (q[0].clone(), [1, 0])
                    } else {
                        (r(b) - &q[0], [-1, 0])
                    };
                    if q[1] > r(d) || wing.0 > main.0 {
                        wing.1
                    } else {
                        main.1
                    }
                } else {
                    main.1
                }
            }
            RoofStyle::Hip => {
                let side = if q[0] <= r(w) / r(2.) {
                    (q[0].clone(), [1, 0])
                } else {
                    (r(w) - &q[0], [-1, 0])
                };
                if side.0 < main.0 { side.1 } else { main.1 }
            }
        }
    };
    let mut labels = BTreeMap::new();
    let mut mesh = source.clone();
    let mut pairs = Vec::new();
    let mut represented = BTreeSet::new();
    for q in &points {
        let q = pf(q);
        let z = height(q);
        let top = [origin[0] + q[0], origin[1] + q[1], z].map(|x| x as f32);
        let low = [top[0], top[1], (z - p.thickness) as f32];
        if top.iter().chain(low.iter()).any(|x| !x.is_finite())
            || low[2] >= top[2]
            || !represented.insert(top.map(f32::to_bits))
        {
            return Err(unsupported(
                "roof dimensions collapse or overflow at represented f32 precision",
            ));
        }
        pairs.push((add_vertex(&mut mesh, top)?, add_vertex(&mut mesh, low)?));
    }
    let mut top_faces = Vec::new();
    let mut bottom = Vec::new();
    let mut sides = Vec::new();
    let mut edges = BTreeMap::<[usize; 2], Vec<[usize; 2]>>::new();
    for ring in rings {
        let n = ring.len();
        let center_q: P = std::array::from_fn(|k| {
            ring.iter().map(|&i| points[i][k].clone()).sum::<Rational>() / r(n as f64)
        });
        let center = pf(&center_q);
        let g = gradient(&center_q);
        let z = height(center);
        if !z.is_finite()
            || !((z - p.thickness) as f32).is_finite()
            || ((z - p.thickness) as f32) >= z as f32
        {
            return Err(unsupported(
                "roof center thickness collapses at represented f32 precision",
            ));
        }
        let t = add_vertex(
            &mut mesh,
            [origin[0] + center[0], origin[1] + center[1], z].map(|x| x as f32),
        )?;
        let u = add_vertex(
            &mut mesh,
            [
                origin[0] + center[0],
                origin[1] + center[1],
                z - p.thickness,
            ]
            .map(|x| x as f32),
        )?;
        for i in 0..n {
            let a = ring[i];
            let b = ring[(i + 1) % n];
            let pa = mesh.vertices[&pairs[a].0].map(f64::from);
            let pb = mesh.vertices[&pairs[b].0].map(f64::from);
            let pc = mesh.vertices[&t].map(f64::from);
            if (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]) <= 0. {
                return Err(unsupported(
                    "roof arrangement triangle collapses or reverses in represented XY",
                ));
            }
            top_faces.push(add_face(
                &mut mesh,
                vec![pairs[a].0, pairs[b].0, t],
                vec![[0.; 2]; 3],
                p.material,
            )?);
            labels.insert(*top_faces.last().unwrap(), (center_q.clone(), g));
            bottom.push(add_face(
                &mut mesh,
                vec![pairs[b].1, pairs[a].1, u],
                vec![[0.; 2]; 3],
                p.material,
            )?);
            let mut k = [a, b];
            k.sort();
            edges.entry(k).or_default().push([a, b]);
        }
    }
    for es in edges.values() {
        if es.len() == 1 {
            let [a, b] = es[0];
            sides.push(add_face(
                &mut mesh,
                vec![pairs[b].0, pairs[a].0, pairs[a].1, pairs[b].1],
                vec![[0.; 2]; 4],
                p.material,
            )?);
        }
    }
    for f in top_faces.iter().chain(&bottom).chain(&sides) {
        let vs = mesh.faces[f].vertices.clone();
        let uvs = vs
            .iter()
            .map(|v| {
                let q = mesh.vertices[v];
                [q[0], q[1]]
            })
            .collect();
        mesh.faces.get_mut(f).unwrap().corner_uvs = uvs;
    }
    rebuild_edges(&mut mesh)?;
    let all = top_faces
        .iter()
        .chain(&bottom)
        .chain(&sides)
        .copied()
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("roof".into(), top_faces.clone()),
            ("underside".into(), bottom),
            ("fascia".into(), sides),
        ]),
        BTreeMap::new(),
    )?;
    let top_set = top_faces.into_iter().collect::<BTreeSet<_>>();
    let mut adjacency = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &f in &top_set {
        let vs = &plan.topology.faces[&f].vertices;
        for i in 0..vs.len() {
            adjacency
                .entry(key([vs[i], vs[(i + 1) % vs.len()]]))
                .or_default()
                .push(f);
        }
    }
    let mut ridge = Vec::new();
    let mut valley = Vec::new();
    let mut eaves = Vec::new();
    for (&id, e) in &plan.topology.edges {
        if let Some(fs) = adjacency.get(&key(e.vertices)) {
            if fs.len() == 1 {
                eaves.push(id);
            } else if fs.len() == 2 {
                let a = &labels[&fs[0]];
                let b = &labels[&fs[1]];
                let jump = (0..2)
                    .map(|i| r(f64::from(b.1[i] - a.1[i])) * (&b.0[i] - &a.0[i]))
                    .sum::<Rational>();
                if jump > Rational::zero() {
                    valley.push(id);
                } else if jump < Rational::zero() {
                    ridge.push(id);
                }
            }
        }
    }
    plan.edge_roles = BTreeMap::from([
        ("ridges".into(), ridge),
        ("valleys".into(), valley),
        ("eaves".into(), eaves),
    ]);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params(style: RoofStyle, footprint: RoofFootprint) -> BuildingRoofParams {
        BuildingRoofParams {
            footprint,
            style,
            eave_height: 3.,
            pitch: 0.5,
            thickness: 0.25,
            overhang: 0.,
            material: 7,
        }
    }
    fn audit(p: &BuildingRoofParams, expected_area: f64) -> OperationPlan {
        let out = plan(&PolyMesh::default(), p).unwrap();
        let mut counts = BTreeMap::new();
        let mut volume = 0.;
        let mut projected = 0.;
        let mut surface_area = 0.;
        for (&id, f) in &out.topology.faces {
            for i in 0..f.vertices.len() {
                *counts
                    .entry(key([f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]]))
                    .or_insert(0) += 1;
            }
            let a = out.topology.vertices[&f.vertices[0]].map(f64::from);
            for i in 1..f.vertices.len() - 1 {
                let b = out.topology.vertices[&f.vertices[i]].map(f64::from);
                let c = out.topology.vertices[&f.vertices[i + 1]].map(f64::from);
                volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.;
                if out.output_roles["roof"].contains(&id) {
                    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    let cross = [
                        ab[1] * ac[2] - ab[2] * ac[1],
                        ab[2] * ac[0] - ab[0] * ac[2],
                        ab[0] * ac[1] - ab[1] * ac[0],
                    ];
                    surface_area += cross.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.;
                    projected +=
                        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.;
                }
            }
        }
        assert!(counts.values().all(|&n| n == 2));
        assert!((projected - expected_area).abs() < 1e-5);
        assert!((surface_area - expected_area * (1. + p.pitch * p.pitch).sqrt()).abs() < 1e-4);
        assert!((volume - expected_area * p.thickness).abs() < 1e-4);
        out
    }
    #[test]
    fn rectangle_styles_have_closed_positive_volume() {
        for style in [RoofStyle::Shed, RoofStyle::Gable, RoofStyle::Hip] {
            let out = audit(
                &params(
                    style,
                    RoofFootprint::Rectangle {
                        min: [0., 0.],
                        size: [8., 4.],
                    },
                ),
                32.,
            );
            let z = out
                .topology
                .vertices
                .values()
                .map(|p| p[2])
                .fold(f32::NEG_INFINITY, f32::max);
            assert_eq!(z, if style == RoofStyle::Shed { 5. } else { 4. });
            assert!(out.edge_roles["valleys"].is_empty());
            if style != RoofStyle::Shed {
                assert!(!out.edge_roles["ridges"].is_empty());
                let length = out.edge_roles["ridges"]
                    .iter()
                    .map(|id| {
                        let e = &out.topology.edges[id];
                        let a = out.topology.vertices[&e.vertices[0]];
                        let b = out.topology.vertices[&e.vertices[1]];
                        (0..3)
                            .map(|i| f64::from(b[i] - a[i]).powi(2))
                            .sum::<f64>()
                            .sqrt()
                    })
                    .sum::<f64>();
                assert!((length - if style == RoofStyle::Gable { 8. } else { 16. }).abs() < 1e-4);
            }
        }
    }
    #[test]
    fn joined_wings_have_real_valleys_and_regenerate() {
        for (w, d, b, l, pitch) in [(8., 4., 3., 9., 0.5), (10., 3., 4., 7., 0.75)] {
            let mut p = params(
                RoofStyle::Gable,
                RoofFootprint::JoinedWings {
                    min: [0., 0.],
                    main_length: w,
                    main_depth: d,
                    wing_width: b,
                    wing_length: l,
                },
            );
            p.pitch = pitch;
            let out = audit(&p, w * d + b * (l - d));
            assert!(!out.edge_roles["valleys"].is_empty());
            assert!(
                out.edge_roles["valleys"]
                    .iter()
                    .any(|id| out.topology.edges[id].vertices.iter().any(|v| {
                        let q = out.topology.vertices[v];
                        q[0] == b as f32 && q[1] == d as f32 && q[2] == 3.
                    })),
                "valley reaches the reentrant L corner"
            );
            assert!(!out.edge_roles["ridges"].is_empty());
        }
    }
    #[test]
    fn overhang_and_square_hip() {
        let mut p = params(
            RoofStyle::Hip,
            RoofFootprint::Rectangle {
                min: [0., 0.],
                size: [4., 4.],
            },
        );
        p.overhang = 0.5;
        audit(&p, 25.);
    }
    #[test]
    fn exact_slivers_reject_and_low_pitch_keeps_roles() {
        let p = params(
            RoofStyle::Gable,
            RoofFootprint::JoinedWings {
                min: [0., 0.],
                main_length: 8.,
                main_depth: 4.,
                wing_width: 3.,
                wing_length: 4. + 1e-13,
            },
        );
        assert!(plan(&PolyMesh::default(), &p).is_err());
        let mut p = params(
            RoofStyle::Gable,
            RoofFootprint::Rectangle {
                min: [0., 0.],
                size: [8., 4.],
            },
        );
        p.eave_height = 0.;
        p.pitch = 1e-10;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        assert!(!out.edge_roles["ridges"].is_empty());
        assert!(out.edge_roles["valleys"].is_empty());
    }
    #[test]
    fn rejects_invalid_or_unrepresentable_controls() {
        let mut p = params(
            RoofStyle::Gable,
            RoofFootprint::Rectangle {
                min: [1e20, 0.],
                size: [8., 4.],
            },
        );
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p.footprint = RoofFootprint::Rectangle {
            min: [0., 0.],
            size: [8., 4.],
        };
        p.thickness = 0.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p.thickness = 0.25;
        p.pitch = f64::NAN;
        assert!(plan(&PolyMesh::default(), &p).is_err());
    }
}
