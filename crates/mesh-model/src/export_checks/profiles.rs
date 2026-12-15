use std::collections::{BTreeMap, BTreeSet};

use num_traits::{Signed, ToPrimitive, Zero};
use serde_json::{Value, json};

use super::boxes::{
    Bounds, BoxBounds, MAX_BOXES, MIN_LENGTH, Rectangle, bounds, check_boundary, expected, planes,
    settings,
};
use super::panels::{Point2, area2, coordinates, edges, options, orient, project, transverse};
use super::{ObjMesh, Rat, rat};

fn profile_rect(value: &Value) -> Result<Bounds<2>, String> {
    bounds(
        value,
        "profile rectangles require exactly min and max",
        "profile rectangle coordinates require finite lossless metre pairs",
        "profile rectangle min must be below max",
    )
}

fn profile_boxes(
    outer: Bounds<2>,
    holes: &[Bounds<2>],
    axis: usize,
    interval: [f64; 2],
) -> Result<Vec<BoxBounds>, String> {
    let [lo, hi] = outer;
    for (i, [min, max]) in holes.iter().enumerate() {
        if (0..2).any(|a| lo[a] >= min[a] || max[a] >= hi[a]) {
            return Err("profile holes must be strictly inside outer rectangle".into());
        }
        if holes[..i].iter().any(|[other_min, other_max]| {
            !(0..2).any(|a| max[a] < other_min[a] || other_max[a] < min[a])
        }) {
            return Err("profile holes must be disjoint, including boundaries".into());
        }
    }
    let planes = planes(std::iter::once(outer).chain(holes.iter().copied()));
    if interval[1] - interval[0] < MIN_LENGTH
        || planes
            .iter()
            .flat_map(|v| v.windows(2))
            .any(|w| w[1] - w[0] < MIN_LENGTH)
    {
        return Err(
            "profile distinct coordinate planes must be at least 1e-30 metres apart".into(),
        );
    }
    let [i, j] = transverse(axis);
    let mut boxes = Vec::new();
    for u in planes[0].windows(2) {
        for v in planes[1].windows(2) {
            if holes
                .iter()
                .any(|[lo, hi]| lo[0] <= u[0] && u[1] <= hi[0] && lo[1] <= v[0] && v[1] <= hi[1])
            {
                continue;
            }
            let mut lo = [interval[0]; 3];
            let mut hi = [interval[1]; 3];
            (lo[i], hi[i]) = (u[0], u[1]);
            (lo[j], hi[j]) = (v[0], v[1]);
            boxes.push([lo, hi]);
            if boxes.len() > MAX_BOXES {
                return Err("profile material grid exceeds 128 boxes".into());
            }
        }
    }
    Ok(boxes)
}

pub fn check_extruded_profile(mesh: &ObjMesh, input: &Value) -> Result<Value, String> {
    let fields = options(
        input,
        &["outer", "holes", "axis", "interval", "tolerance"],
        &["grid_panels"],
    )?;
    let axis = match fields["axis"].as_str() {
        Some("X") => 0,
        Some("Y") => 1,
        Some("Z") => 2,
        _ => return Err("profile axis requires X, Y or Z".into()),
    };
    let interval = coordinates::<2>(&fields["interval"])
        .filter(|p| p[0] < p[1])
        .ok_or("profile interval requires increasing finite metre coordinates")?;
    let holes = fields["holes"]
        .as_array()
        .filter(|v| v.len() <= 16)
        .ok_or("profile holes requires at most 16 rectangles")?;
    let outer = profile_rect(&fields["outer"])?;
    let holes = holes
        .iter()
        .map(profile_rect)
        .collect::<Result<Vec<_>, _>>()?;
    let boxes = profile_boxes(outer, &holes, axis, interval)?;
    let (tolerance, grid_panels) = settings(fields)?;
    let (rectangles, counts) = expected(&boxes, &[])?;
    let mut report = check_boundary(mesh, &rectangles, counts, tolerance, grid_panels, "union")?;
    report["profile"] = json!({"axis":fields["axis"],"interval":fields["interval"],
        "holes":holes.len(),"material_boxes":boxes.len()});
    if report["ok"] == true {
        match coverage(mesh, &rectangles, &boxes, tolerance) {
            Ok(proof) => report["coverage"] = proof,
            Err(reason) => {
                report["coverage"] = json!({"ok":false,"reason":reason});
                report["ok"] = json!(false);
                report["issues"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"code":"profile_coverage_failed","reason":reason}));
            }
        }
    } else {
        report["coverage"] = json!({"ok":false,"reason":"prerequisite_failed"});
    }
    Ok(report)
}

// Exact convex clipping against a counterclockwise boundary.
fn clipped_area2(poly: &[Point2], boundary: &[Point2]) -> Rat {
    let mut poly = poly.to_vec();
    for (a, b) in edges(boundary) {
        let mut output = Vec::new();
        for (p, q) in edges(&poly) {
            let sp = orient(a, b, p);
            let sq = orient(a, b, q);
            if !sp.is_negative() {
                output.push(p.clone());
            }
            if (sp.is_negative() && sq.is_positive()) || (sq.is_negative() && sp.is_positive()) {
                let t = &sp / (&sp - sq);
                output.push(std::array::from_fn(|i| &p[i] + &t * (&q[i] - &p[i])));
            } else if sp.is_negative() && sq.is_zero() {
                output.push(q.clone());
            }
        }
        poly = output;
        if poly.is_empty() {
            break;
        }
    }
    area2(&poly).abs()
}

type PlaneKey = (usize, i8, Rat);
type PlanePolygons = BTreeMap<PlaneKey, Vec<Vec<Point2>>>;

fn coverage(
    mesh: &ObjMesh,
    rectangles: &[Rectangle],
    boxes: &[BoxBounds],
    tolerance: f64,
) -> Result<Value, &'static str> {
    let tolerance = rat(tolerance);
    let authored =
        planes(boxes.iter().copied()).map(|ps| ps.into_iter().map(rat).collect::<Vec<_>>());
    let mut observed = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let mut actual = PlanePolygons::new();
    let mut plane_order = Vec::new();
    for triangle in &mesh.triangles {
        let points = triangle.map(|i| mesh.positions[i]);
        let mut axes =
            (0..3).filter(|&a| points[0][a] == points[1][a] && points[1][a] == points[2][a]);
        let axis = axes.next().ok_or("triangle_not_exactly_axis_planar")?;
        if axes.next().is_some() {
            return Err("triangle_not_exactly_axis_planar");
        }
        let plane = rat(points[0][axis]);
        observed[axis].insert(plane.clone());
        let mut poly = points.map(|p| project(p, axis));
        let cross = orient(&poly[0], &poly[1], &poly[2]);
        let sign = (if cross.is_positive() { 1 } else { -1 }) * (if axis == 1 { -1 } else { 1 });
        if cross.is_negative() {
            poly.reverse();
        }
        let key = (axis, sign, plane);
        let group = actual.entry(key.clone()).or_default();
        if group.is_empty() {
            plane_order.push(key);
        }
        group.push(poly.to_vec());
    }
    let mut maps = Vec::new();
    let mut displacement = Vec::new();
    for (source, dest) in authored.into_iter().zip(observed) {
        if source.len() != dest.len() {
            return Err("coordinate_plane_count_mismatch");
        }
        if dest.iter().any(|p| {
            source
                .iter()
                .filter(|q| (p - *q).abs() <= tolerance)
                .count()
                != 1
        }) || source
            .iter()
            .any(|p| dest.iter().filter(|q| (p - *q).abs() <= tolerance).count() != 1)
        {
            return Err("unmatched_or_ambiguous_coordinate_plane");
        }
        let map: BTreeMap<_, _> = source.into_iter().zip(dest).collect();
        displacement.push(map.iter().map(|(p, q)| (p - q).abs()).max().unwrap());
        maps.push(map);
    }
    if displacement.iter().map(|d| d * d).sum::<Rat>() > &tolerance * &tolerance {
        return Err("coordinate_transport_exceeds_tolerance");
    }
    let mut expected = PlanePolygons::new();
    for rect in rectangles {
        let [i, j] = transverse(rect.axis);
        let [u0, u1] = rect.bounds[0].map(|x| maps[i][&rat(x)].clone());
        let [v0, v1] = rect.bounds[1].map(|x| maps[j][&rat(x)].clone());
        let key = (
            rect.axis,
            rect.sign,
            maps[rect.axis][&rat(rect.plane)].clone(),
        );
        expected.entry(key).or_default().push(vec![
            [u0.clone(), v0.clone()],
            [u1.clone(), v0],
            [u1, v1.clone()],
            [u0, v1],
        ]);
    }
    let work = actual
        .iter()
        .map(|(key, polys)| {
            let n = polys.len();
            n * expected.get(key).map_or(0, Vec::len) + n * (n - 1) / 2
        })
        .sum::<usize>();
    if work > 2_000_000 {
        return Err("coverage_pair_budget_exceeded");
    }
    for key in plane_order {
        let polys = &actual[&key];
        let rects = expected.get(&key).map_or(&[][..], Vec::as_slice);
        for (i, poly) in polys.iter().enumerate() {
            if rects.iter().map(|r| clipped_area2(poly, r)).sum::<Rat>() != area2(poly).abs() {
                return Err("triangle_spans_void_or_wrong_plane");
            }
            if polys[..i]
                .iter()
                .any(|other| clipped_area2(poly, other).is_positive())
            {
                return Err("overlapping_triangle_coverage");
            }
        }
    }
    for (key, rects) in expected {
        let observed_area = actual
            .get(&key)
            .into_iter()
            .flatten()
            .map(|p| area2(p).abs())
            .sum::<Rat>();
        if observed_area != rects.iter().map(|p| area2(p).abs()).sum::<Rat>() {
            return Err("incomplete_surface_coverage");
        }
    }
    Ok(
        json!({"ok":true,"policy":"exact_represented_planar_area_coverage_v1","pairs":work,
        "transport_max_axis_displacement":displacement.iter().map(|d| d.to_f64().unwrap()).collect::<Vec<_>>(),
        "transport_policy":"sorted_axis_plane_bijection_v1"}),
    )
}
