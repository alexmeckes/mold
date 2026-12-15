use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};

use super::panels::{
    self, MAX_ABS_COORDINATE, bounded_number, coordinates, distance, dominant, edges, options,
    orient, sign, transverse,
};
use super::{ObjMesh, check_obj, fsum, hypot, rat};

pub(super) const MAX_BOXES: usize = 128;
pub(super) const MIN_LENGTH: f64 = 1e-30;
const GRID_SCOPE: &str = "exposed_grid_rectangle_correspondence";
const MAX_GRID_CELLS: usize = 100_000;
const MAX_OCCUPANCY_VISITS: usize = 1_000_000;
const MAX_RECTANGLES: usize = 4096;
const MAX_OBJ_COUNT: usize = 8192;
const MAX_DISTANCE_PAIRS: usize = 2_000_000;
const SAMPLE_LIMIT: usize = 8;

pub(super) type Bounds<const N: usize> = [[f64; N]; 2];
pub(super) type BoxBounds = Bounds<3>;

#[derive(Clone, Copy)]
pub(super) struct Rectangle {
    pub axis: usize,
    pub sign: i8,
    pub plane: f64,
    pub bounds: [[f64; 2]; 2],
}

impl Rectangle {
    fn point(self, u: f64, v: f64) -> [f64; 3] {
        let [i, j] = transverse(self.axis);
        let mut point = [self.plane; 3];
        point[i] = u;
        point[j] = v;
        point
    }

    fn corners(self) -> [[f64; 3]; 4] {
        let [[u0, u1], [v0, v1]] = self.bounds;
        let mut result = [
            self.point(u0, v0),
            self.point(u1, v0),
            self.point(u1, v1),
            self.point(u0, v1),
        ];
        if self.sign != if self.axis == 1 { -1 } else { 1 } {
            result.reverse();
        }
        result
    }

    fn samples(self) -> impl Iterator<Item = [f64; 3]> {
        let [[u0, u1], [v0, v1]] = self.bounds;
        [u0, u0 + (u1 - u0) / 2.0, u1]
            .into_iter()
            .flat_map(move |u| {
                [v0, v0 + (v1 - v0) / 2.0, v1]
                    .into_iter()
                    .map(move |v| self.point(u, v))
            })
    }

    fn distance(self, p: [f64; 3]) -> f64 {
        let [i, j] = transverse(self.axis);
        let distances = [i, j].map(|k| {
            let [lo, hi] = self.bounds[usize::from(k == j)];
            (lo - p[k]).max(0.0).max(p[k] - hi)
        });
        hypot([p[self.axis] - self.plane, distances[0], distances[1]])
    }
}

pub(super) fn bounds<const N: usize>(
    value: &Value,
    keys: &'static str,
    numbers: &'static str,
    order: &'static str,
) -> Result<Bounds<N>, String> {
    let map = value.as_object().filter(|map| map.len() == 2).ok_or(keys)?;
    let lo: [f64; N] = coordinates(map.get("min").ok_or(keys)?).ok_or(numbers)?;
    let hi: [f64; N] = coordinates(map.get("max").ok_or(keys)?).ok_or(numbers)?;
    if (0..N).any(|i| lo[i] >= hi[i]) {
        return Err(order.into());
    }
    Ok([lo, hi])
}

fn boxes(value: &Value, name: &str) -> Result<Vec<BoxBounds>, String> {
    let entries = value
        .as_array()
        .filter(|v| (1..=MAX_BOXES).contains(&v.len()))
        .ok_or_else(|| format!("{name} requires 1 to 128 axis-aligned boxes"))?;
    entries
        .iter()
        .map(|v| {
            bounds(
                v,
                "each box requires exactly min and max",
                "box coordinates require finite, losslessly representable XYZ with abs <= 1e30",
                "each box min must be strictly less than max on every axis",
            )
        })
        .collect()
}

pub(super) fn planes<const N: usize>(boxes: impl Iterator<Item = Bounds<N>>) -> [Vec<f64>; N] {
    let mut axes = std::array::from_fn(|_| Vec::new());
    for bounds in boxes {
        for (axis, coordinates) in axes.iter_mut().enumerate() {
            coordinates.extend([bounds[0][axis], bounds[1][axis]]);
        }
    }
    for values in &mut axes {
        values.sort_by(|a, b| a.partial_cmp(b).unwrap());
        values.dedup();
    }
    axes
}

fn point_key(point: [f64; 3]) -> [u64; 3] {
    point.map(|x| if x == 0.0 { 0 } else { x.to_bits() })
}

fn grid_cage(rectangles: &[Rectangle]) -> (Vec<[f64; 3]>, Vec<Vec<usize>>) {
    let mut vertices = Vec::new();
    let mut indices = HashMap::new();
    let faces = rectangles
        .iter()
        .map(|rect| {
            rect.corners()
                .into_iter()
                .map(|p| {
                    *indices.entry(point_key(p)).or_insert_with(|| {
                        let i = vertices.len();
                        vertices.push(p);
                        i
                    })
                })
                .collect()
        })
        .collect();
    (vertices, faces)
}

fn components(
    nodes: impl IntoIterator<Item = usize>,
    adjacency: &HashMap<usize, Vec<usize>>,
) -> usize {
    let mut remaining: BTreeSet<_> = nodes.into_iter().collect();
    let mut count = 0;
    while let Some(seed) = remaining.pop_first() {
        count += 1;
        let mut pending = vec![seed];
        while let Some(index) = pending.pop() {
            for &next in adjacency.get(&index).into_iter().flatten() {
                if remaining.remove(&next) {
                    pending.push(next);
                }
            }
        }
    }
    count
}

fn boundary_topology(rectangles: &[Rectangle]) -> Result<(usize, i64), String> {
    let (vertices, faces) = grid_cage(rectangles);
    let mut uses = HashMap::<_, Vec<_>>::new();
    let mut incident = vec![Vec::new(); vertices.len()];
    for (index, face) in faces.iter().enumerate() {
        for (&a, &b) in edges(face) {
            uses.entry((a.min(b), a.max(b))).or_default().push(index);
            incident[a].push(index);
        }
    }
    let mut adjacency = HashMap::<_, Vec<_>>::new();
    let mut links = vec![HashMap::<_, Vec<_>>::new(); vertices.len()];
    for (&(a, b), pair) in &uses {
        let [i, j] = pair.as_slice() else {
            return Err(
                "box union boundary is nonmanifold (edge-only contacts are unsupported)".into(),
            );
        };
        adjacency.entry(*i).or_default().push(*j);
        adjacency.entry(*j).or_default().push(*i);
        for vertex in [a, b] {
            links[vertex].entry(*i).or_default().push(*j);
            links[vertex].entry(*j).or_default().push(*i);
        }
    }
    if incident
        .iter()
        .zip(links)
        .any(|(faces, links)| components(faces.iter().copied(), &links) != 1)
    {
        return Err(
            "box union boundary is nonmanifold (vertex-only contacts are unsupported)".into(),
        );
    }
    Ok((
        components(0..faces.len(), &adjacency),
        vertices.len() as i64 - uses.len() as i64 + faces.len() as i64,
    ))
}

pub(super) fn expected(
    boxes: &[BoxBounds],
    cutters: &[BoxBounds],
) -> Result<(Vec<Rectangle>, Value), String> {
    let kind = if cutters.is_empty() {
        "union"
    } else {
        "difference"
    };
    let all = boxes.iter().chain(cutters).copied();
    let axes = planes(all.clone());
    if axes
        .iter()
        .flat_map(|v| v.windows(2))
        .any(|w| w[1] - w[0] < MIN_LENGTH)
    {
        return Err("distinct box coordinate planes must be at least 1e-30 metres apart".into());
    }
    let cells: usize = axes.iter().map(|v| v.len() - 1).product();
    if cells > MAX_GRID_CELLS {
        return Err(format!(
            "box {kind} grid budget exceeded: {cells} > {MAX_GRID_CELLS} cells"
        ));
    }
    let spans: Vec<_> = all
        .map(|[lo, hi]| {
            std::array::from_fn::<_, 3, _>(|i| {
                let index = |x: f64| {
                    axes[i]
                        .binary_search_by(|v| v.partial_cmp(&x).unwrap())
                        .unwrap()
                };
                index(lo[i])..index(hi[i])
            })
        })
        .collect();
    let visits: usize = spans
        .iter()
        .map(|ranges| ranges.iter().map(|r| r.len()).product::<usize>())
        .sum();
    if visits > MAX_OCCUPANCY_VISITS {
        return Err(format!(
            "box occupancy budget exceeded: {visits} > {MAX_OCCUPANCY_VISITS} visits"
        ));
    }
    let mut occupied = BTreeSet::new();
    let mut additive = 0;
    for (index, [xs, ys, zs]) in spans.into_iter().enumerate() {
        if index == boxes.len() {
            additive = occupied.len();
        }
        for x in xs {
            for y in ys.clone() {
                for z in zs.clone() {
                    if index < boxes.len() {
                        occupied.insert([x, y, z]);
                    } else {
                        occupied.remove(&[x, y, z]);
                    }
                }
            }
        }
    }
    if occupied.is_empty() {
        return Err("box difference must retain positive material volume".into());
    }
    if !cutters.is_empty() && occupied.len() == additive {
        return Err("box difference requires effective overall subtraction".into());
    }
    let mut rectangles = Vec::new();
    for cell in &occupied {
        for axis in 0..3 {
            for sign in [-1, 1] {
                let mut neighbor = *cell;
                if let Some(n) = cell[axis].checked_add_signed(sign as isize) {
                    neighbor[axis] = n;
                    if occupied.contains(&neighbor) {
                        continue;
                    }
                }
                if rectangles.len() == MAX_RECTANGLES {
                    return Err(format!(
                        "box {kind} exposed rectangle budget exceeded: > {MAX_RECTANGLES}"
                    ));
                }
                rectangles.push(Rectangle {
                    axis,
                    sign,
                    plane: axes[axis][cell[axis] + usize::from(sign > 0)],
                    bounds: transverse(axis).map(|i| [axes[i][cell[i]], axes[i][cell[i] + 1]]),
                });
            }
        }
    }
    let (shells, euler) = boundary_topology(&rectangles)?;
    let mut counts = json!({"boxes":boxes.len(), "grid_cells":cells, "occupied_cells":occupied.len(),
        "occupancy_visits":visits,"exposed_rectangles":rectangles.len(),"expected_boundary_shells":shells});
    if !cutters.is_empty() {
        counts["cutters"] = json!(cutters.len());
        counts["removed_cells"] = json!(additive - occupied.len());
        counts["expected_euler_characteristic"] = json!(euler);
    }
    Ok((rectangles, counts))
}

fn orient_sign(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i8 {
    let left = (b[0] - a[0]) * (c[1] - a[1]);
    let right = (b[1] - a[1]) * (c[0] - a[0]);
    let value = left - right;
    if value.abs() > 1e-14 * (left.abs() + right.abs()) {
        return if value > 0.0 { 1 } else { -1 };
    }
    sign(&orient(&a.map(rat), &b.map(rat), &c.map(rat)))
}

struct Triangle {
    points: [[f64; 3]; 3],
    normal: [f64; 3],
    keep: [usize; 2],
    projection: [[f64; 2]; 3],
    sign: i8,
    lengths: [f64; 3],
}

impl Triangle {
    fn frame(points: [[f64; 3]; 3]) -> Option<Self> {
        let [a, b, c] = points;
        let lengths = [distance(a, b), distance(b, c), distance(c, a)];
        if lengths.into_iter().fold(f64::INFINITY, f64::min) < MIN_LENGTH {
            return None;
        }
        let scale = lengths.into_iter().fold(0.0, f64::max);
        let u = std::array::from_fn::<_, 3, _>(|i| (b[i] - a[i]) / scale);
        let v = std::array::from_fn::<_, 3, _>(|i| (c[i] - a[i]) / scale);
        let normal = std::array::from_fn(|i| {
            u[(i + 1) % 3] * v[(i + 2) % 3] - u[(i + 2) % 3] * v[(i + 1) % 3]
        });
        let length = hypot(normal);
        if length == 0.0 {
            return None;
        }
        let normal = normal.map(|x| x / length);
        let keep = transverse(dominant(normal));
        let projection = points.map(|p| keep.map(|i| p[i]));
        let [a, b, c] = projection;
        let sign = orient_sign(a, b, c);
        (sign != 0).then_some(Self {
            points,
            normal,
            keep,
            projection,
            sign,
            lengths,
        })
    }

    fn samples(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.points
            .into_iter()
            .chain(
                edges(&self.points)
                    .map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) / 2.0)),
            )
            .chain(std::iter::once(std::array::from_fn(|i| {
                fsum(self.points.map(|p| p[i] / 3.0))
            })))
    }

    fn distance(&self, p: [f64; 3]) -> f64 {
        let height = fsum((0..3).map(|i| (p[i] - self.points[0][i]) * self.normal[i]));
        let q = self.keep.map(|i| p[i] - height * self.normal[i]);
        if edges(&self.projection).all(|(&a, &b)| orient_sign(a, b, q) * self.sign >= 0) {
            return height.abs();
        }
        edges(&self.points)
            .zip(self.lengths)
            .map(|((&a, &b), length)| {
                if p == a || p == b {
                    return 0.0;
                }
                let unit = std::array::from_fn::<_, 3, _>(|i| (b[i] - a[i]) / length);
                let along = fsum((0..3).map(|i| (p[i] - a[i]) * unit[i])).clamp(0.0, length);
                hypot(std::array::from_fn::<_, 3, _>(|i| {
                    p[i] - a[i] - along * unit[i]
                }))
            })
            .fold(f64::INFINITY, f64::min)
    }
}

pub(super) fn settings(fields: &serde_json::Map<String, Value>) -> Result<(f64, bool), String> {
    let tolerance = bounded_number(&fields["tolerance"])
        .filter(|x| *x >= 0.0)
        .ok_or("tolerance requires a finite, nonnegative value <= 1e30")?;
    let grid_panels = fields
        .get("grid_panels")
        .map(|v| v.as_bool().ok_or("grid_panels requires a boolean"))
        .transpose()?
        .unwrap_or(false);
    Ok((tolerance, grid_panels))
}

pub fn check_box_union(mesh: &ObjMesh, input: &Value) -> Result<Value, String> {
    let fields = options(input, &["boxes", "tolerance"], &["grid_panels"])?;
    let (tolerance, grid_panels) = settings(fields)?;
    let (rectangles, counts) = expected(&boxes(&fields["boxes"], "boxes")?, &[])?;
    check_boundary(mesh, &rectangles, counts, tolerance, grid_panels, "union")
}

pub fn check_box_difference(mesh: &ObjMesh, input: &Value) -> Result<Value, String> {
    let fields = options(input, &["boxes", "cutters", "tolerance"], &["grid_panels"])?;
    let (tolerance, grid_panels) = settings(fields)?;
    let (rectangles, counts) = expected(
        &boxes(&fields["boxes"], "boxes")?,
        &boxes(&fields["cutters"], "cutters")?,
    )?;
    check_boundary(
        mesh,
        &rectangles,
        counts,
        tolerance,
        grid_panels,
        "difference",
    )
}

fn issue(report: &mut Value, code: &str, mut details: Value) {
    details["code"] = json!(code);
    report["issues"].as_array_mut().unwrap().push(details);
}

pub(super) fn check_boundary(
    mesh: &ObjMesh,
    rectangles: &[Rectangle],
    counts: Value,
    tolerance: f64,
    grid_panels: bool,
    kind: &str,
) -> Result<Value, String> {
    mesh.validate()?;
    let mut report = json!({"ok":false,"tolerance":tolerance,"units":"metres","up_axis":"Z",
        "policy":"bidirectional_surface_samples_v1","counts":counts,"issues":[],"surface":null,"obj":null,
        "grid_panels":null,"limitations":["finite_samples_not_hausdorff","global_self_intersections_not_checked"]});
    let nv = mesh.positions.len();
    let nt = mesh.triangles.len();
    let pairs = nt * rectangles.len() * 16;
    for (key, value) in [
        ("vertices", nv),
        ("triangles", nt),
        ("triangle_samples", 7 * nt),
        ("rectangle_samples", 9 * rectangles.len()),
        ("distance_pairs", pairs),
    ] {
        report["counts"][key] = json!(value);
    }
    if grid_panels {
        report["grid_panels"] = json!({"ok":false,"status":"not_run","scope":GRID_SCOPE,
            "issues":[{"code":format!("preliminary_box_{kind}_checks_failed")}]});
    }
    let fail = |mut report: Value, code: &str, details: Value| {
        issue(&mut report, code, details);
        Ok(report)
    };
    if nv > MAX_OBJ_COUNT || nt > MAX_OBJ_COUNT {
        return fail(
            report,
            "obj_budget_exceeded",
            json!({"max_vertices":MAX_OBJ_COUNT,"max_triangles":MAX_OBJ_COUNT}),
        );
    }
    if mesh
        .positions
        .iter()
        .flatten()
        .any(|x| x.abs() > MAX_ABS_COORDINATE)
    {
        return fail(
            report,
            "obj_coordinate_range",
            json!({"max_abs_coordinate":MAX_ABS_COORDINATE}),
        );
    }
    if pairs > MAX_DISTANCE_PAIRS {
        return fail(
            report,
            "distance_pair_budget_exceeded",
            json!({"limit":MAX_DISTANCE_PAIRS}),
        );
    }
    let cage = grid_panels.then(|| grid_cage(rectangles));
    if let Some((vertices, faces)) = &cage {
        report["counts"]["grid_panel_vertices"] = json!(vertices.len());
        report["counts"]["grid_panel_faces"] = json!(faces.len());
        if vertices.len() > panels::MAX_VERTICES
            || faces.len() > panels::MAX_FACES
            || 4 * faces.len() > panels::MAX_CORNERS
            || nv > panels::MAX_VERTICES
            || nt > panels::MAX_TRIANGLES
        {
            let limits = json!({"vertices":panels::MAX_VERTICES,"faces":panels::MAX_FACES,
                "corners":panels::MAX_CORNERS,"triangles":panels::MAX_TRIANGLES});
            report["grid_panels"] = json!({"ok":false,"status":"rejected","scope":GRID_SCOPE,
                "issues":[{"code":"grid_panel_budget_exceeded","limits":limits}]});
            return fail(
                report,
                "grid_panel_budget_exceeded",
                json!({"limits":limits}),
            );
        }
    }
    report["obj"] = check_obj(mesh, None)?;
    let topology = &report["obj"];
    if topology["ok"] != true
        || topology["topology"]["closed"] != true
        || topology["topology"]["consistently_oriented"] != true
    {
        return fail(
            report,
            "requires_closed_consistently_oriented_manifold",
            json!({}),
        );
    }
    let actual_shells = topology["counts"]["components"].clone();
    let actual_euler = topology["topology"]["euler_characteristic"].clone();
    let expected_shells = report["counts"]["expected_boundary_shells"].clone();
    let expected_euler = report["counts"]["expected_euler_characteristic"].clone();
    report["counts"]["actual_boundary_shells"] = actual_shells.clone();
    if actual_shells != expected_shells {
        issue(
            &mut report,
            "boundary_shell_count_mismatch",
            json!({"expected":expected_shells,"actual":actual_shells}),
        );
    }
    if !expected_euler.is_null() {
        report["counts"]["actual_euler_characteristic"] = actual_euler.clone();
        if actual_euler != expected_euler {
            issue(
                &mut report,
                "euler_characteristic_mismatch",
                json!({"expected":expected_euler,"actual":actual_euler}),
            );
        }
    }
    let mut frames = Vec::with_capacity(nt);
    let mut invalid = Vec::new();
    for (index, t) in mesh.triangles.iter().enumerate() {
        match Triangle::frame(t.map(|i| mesh.positions[i])) {
            Some(frame) => frames.push(frame),
            None => invalid.push(index + 1),
        }
    }
    if !invalid.is_empty() {
        return fail(
            report,
            "degenerate_or_numerically_unsupported_triangles",
            json!({"count":invalid.len(),
            "samples":invalid.iter().take(SAMPLE_LIMIT).collect::<Vec<_>>(),"min_edge_length":MIN_LENGTH}),
        );
    }
    let (mut actual_bad, mut orientation_bad, mut expected_bad) =
        (Vec::new(), Vec::new(), Vec::new());
    let (mut actual_max, mut expected_max) = (0.0_f64, 0.0_f64);
    for (index, frame) in frames.iter().enumerate() {
        let axis = dominant(frame.normal);
        let (mut wrong_distance, mut wrong_orientation) = (false, false);
        for p in frame.samples() {
            let (mut nearest, mut outward) = (f64::INFINITY, false);
            for &rect in rectangles {
                let distance = rect.distance(p);
                nearest = nearest.min(distance);
                outward |= rect.axis == axis
                    && frame.normal[axis] * f64::from(rect.sign) > 0.0
                    && distance <= tolerance;
            }
            actual_max = actual_max.max(nearest);
            wrong_distance |= nearest > tolerance;
            wrong_orientation |= !outward;
        }
        if wrong_distance {
            actual_bad.push(index + 1);
        }
        if wrong_orientation {
            orientation_bad.push(index + 1);
        }
    }
    for (index, &rect) in rectangles.iter().enumerate() {
        let mut wrong = false;
        for p in rect.samples() {
            let nearest = frames
                .iter()
                .map(|frame| frame.distance(p))
                .fold(f64::INFINITY, f64::min);
            expected_max = expected_max.max(nearest);
            wrong |= nearest > tolerance;
        }
        if wrong {
            expected_bad.push(index);
        }
    }
    report["surface"] = json!({(format!("triangle_to_{kind}_max")):actual_max,(format!("{kind}_to_triangle_max")):expected_max,
        "triangles_off_surface_count":actual_bad.len(),"triangles_without_outward_match_count":orientation_bad.len(),
        "uncovered_rectangles_count":expected_bad.len()});
    for (code, bad) in [
        ("triangles_off_expected_surface", actual_bad),
        ("triangles_without_outward_match", orientation_bad),
        ("expected_surface_not_covered", expected_bad),
    ] {
        if !bad.is_empty() {
            issue(
                &mut report,
                code,
                json!({"count":bad.len(),"samples":bad.iter().take(SAMPLE_LIMIT).collect::<Vec<_>>()}),
            );
        }
    }
    if let Some((vertices, faces)) = cage {
        let mut proof = panels::check_cage(mesh, &vertices, &faces, tolerance)?;
        proof["status"] = json!("checked");
        proof["scope"] = json!(GRID_SCOPE);
        if proof["ok"] != true {
            issue(&mut report, "grid_panel_correspondence_failed", json!({}));
        }
        report["grid_panels"] = proof;
    }
    report["ok"] = json!(report["issues"].as_array().unwrap().is_empty());
    Ok(report)
}
