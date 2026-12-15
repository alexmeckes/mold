use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use num_traits::{Signed, ToPrimitive, Zero};
use serde_json::{Map, Value, json};

use super::{ObjMesh, Rat, bounded_number, check_obj, rat, read_obj, require_positive_volume};

const MAX_PROBES: usize = 32;
const MAX_BATCHED_PROBES: usize = 1024;
const MAX_TRIANGLES: usize = 100_000;
const MAX_PROBE_TRIANGLE_TESTS: usize = 2_000_000;
const MAX_EXACT_TRIANGLE_TESTS: usize = 20_000;
const MAX_SECTOR_TESTS: usize = 100_000;
const MAX_INTERVALS: usize = 4096;
const MAX_FRACTION_BITS: u64 = 16_384;

type Point = [Rat; 2];

struct Probe<'a> {
    name: &'a str,
    axis: usize,
    at: [f64; 2],
    expected: Option<Vec<[f64; 2]>>,
}

fn number(value: &Value, label: &str) -> Result<f64, String> {
    if !value.is_number() {
        return Err(format!("{label} must be a finite f64 number"));
    }
    bounded_number(value).ok_or_else(|| {
        format!("{label} must be a finite representable f64 within coordinate bounds")
    })
}

fn probes(options: &Value, batched: bool) -> Result<(f64, Vec<Probe<'_>>), String> {
    super::panels::options(options, &["probes", "tolerance"], &["probe_order"])?;
    let max_probes = if batched {
        MAX_BATCHED_PROBES
    } else {
        MAX_PROBES
    };
    let read_probes = || {
        options["probes"]
            .as_object()
            .filter(|probes| (1..=max_probes).contains(&probes.len()))
            .ok_or_else(|| format!("probes must map 1 to {max_probes} names to probe objects"))
    };
    if batched {
        read_probes()?;
    }
    let tolerance = number(&options["tolerance"], "tolerance")?;
    if tolerance < 0.0 {
        return Err("tolerance must be nonnegative".into());
    }
    let fields = ordered_fields(read_probes()?, options.get("probe_order"), "probe_order")?;
    let mut total_expected = 0;
    let mut result = Vec::with_capacity(fields.len());
    for batch in fields.chunks(MAX_PROBES) {
        let mut batch_expected = 0;
        for &(name, probe) in batch {
            let probe = parse_probe(name, probe)?;
            batch_expected += probe.expected.as_ref().map_or(0, Vec::len);
            if batch_expected > MAX_INTERVALS {
                return Err("expected interval budget exceeded".into());
            }
            result.push(probe);
        }
        total_expected += batch_expected;
        if total_expected > MAX_INTERVALS {
            return Err("expected interval budget exceeded".into());
        }
    }
    Ok((tolerance, result))
}

fn parse_probe<'a>(name: &'a str, probe: &Value) -> Result<Probe<'a>, String> {
    if name.is_empty() || name.chars().count() > 256 {
        return Err("probe names must contain 1 to 256 characters".into());
    }
    let label = format!("probe {}", repr(name));
    if !probe.as_object().is_some_and(|object| {
        object.contains_key("axis")
            && object.contains_key("at")
            && object
                .keys()
                .all(|key| matches!(key.as_str(), "axis" | "at" | "expected"))
    }) {
        return Err(format!(
            "{label} requires axis, at and optional expected only"
        ));
    }
    let axis = match probe["axis"].as_str() {
        Some("X") => 0,
        Some("Y") => 1,
        Some("Z") => 2,
        _ => return Err(format!("{label} axis must be X, Y or Z")),
    };
    let at =
        pair(&probe["at"]).ok_or_else(|| format!("{label} at requires two world coordinates"))?;
    let at = [
        number(&at[0], "at coordinate")?,
        number(&at[1], "at coordinate")?,
    ];
    let expected = probe
        .get("expected")
        .map(|expected| parse_expected(expected, &label))
        .transpose()?;
    Ok(Probe {
        name,
        axis,
        at,
        expected,
    })
}

fn parse_expected(expected: &Value, label: &str) -> Result<Vec<[f64; 2]>, String> {
    let expected = expected
        .as_array()
        .filter(|list| list.len() <= MAX_INTERVALS)
        .ok_or_else(|| format!("{label} expected must be a bounded interval list"))?;
    let mut intervals = Vec::<[f64; 2]>::with_capacity(expected.len());
    for interval in expected {
        let pair = pair(interval).ok_or("expected intervals require [lower, upper] endpoints")?;
        let lower = number(&pair[0], "expected endpoint")?;
        let upper = number(&pair[1], "expected endpoint")?;
        if lower >= upper
            || intervals
                .last()
                .is_some_and(|previous| lower <= previous[1])
        {
            return Err("expected intervals must have positive length and be sorted, disjoint and separated".into());
        }
        intervals.push([lower, upper]);
    }
    Ok(intervals)
}

/// The SDK sends insertion order explicitly because JSON object order is not part
/// of the native map contract. Without an explicit order, use map iteration order.
pub(super) fn ordered_fields<'a>(
    fields: &'a Map<String, Value>,
    order: Option<&Value>,
    label: &str,
) -> Result<Vec<(&'a String, &'a Value)>, String> {
    let Some(order) = order else {
        return Ok(fields.iter().collect());
    };
    let error = || format!("{label} must be an exact permutation of the names");
    let names = order
        .as_array()
        .filter(|names| names.len() == fields.len())
        .ok_or_else(error)?;
    let mut seen = HashSet::new();
    names
        .iter()
        .map(|name| {
            let name = name
                .as_str()
                .filter(|name| seen.insert(*name))
                .ok_or_else(error)?;
            fields.get_key_value(name).ok_or_else(error)
        })
        .collect()
}

fn pair(value: &Value) -> Option<&[Value; 2]> {
    value.as_array()?.as_slice().try_into().ok()
}

fn repr(name: &str) -> String {
    let quote = if name.contains('\'') && !name.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut result = String::from(quote);
    for ch in name.chars() {
        match ch {
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            ch if ch == quote || ch == '\\' => {
                result.push('\\');
                result.push(ch);
            }
            ch if ch.is_control() && u32::from(ch) <= 255 => {
                result.push_str(&format!("\\x{:02x}", u32::from(ch)));
            }
            ch => result.push(ch),
        }
    }
    result.push(quote);
    result
}

fn bounded(value: Rat) -> Result<Rat, String> {
    if value.numer().bits().max(value.denom().bits()) > MAX_FRACTION_BITS {
        return Err("exact arithmetic numerator/denominator budget exceeded".into());
    }
    Ok(value)
}

fn difference(a: &Point, b: &Point) -> Point {
    [&a[0] - &b[0], &a[1] - &b[1]]
}

fn cross(a: &Point, b: &Point) -> Result<Rat, String> {
    bounded(&a[0] * &b[1] - &a[1] * &b[0])
}

fn orient(a: &Point, b: &Point, c: &Point) -> Result<Rat, String> {
    cross(&difference(b, a), &difference(c, a))
}

fn angle_order(a: &Point, b: &Point) -> Result<Ordering, String> {
    let half = |p: &Point| p[1].is_negative() || (p[1].is_zero() && p[0].is_negative());
    let order = half(a).cmp(&half(b));
    if order != Ordering::Equal {
        return Ok(order);
    }
    let cross = cross(a, b)?;
    Ok(cross.cmp(&Rat::zero()).reverse())
}

struct Hit {
    support: Vec<usize>,
    negative_normal: bool,
    vertices: [Point; 3],
    constraints: Vec<Point>,
    negative_area: bool,
}

#[derive(Default)]
struct Work {
    exact: usize,
    sectors: usize,
}

fn check_fan(hits: &[Hit], point: &Point, work: &mut Work) -> Result<(), String> {
    let first = &hits[0];
    if hits
        .iter()
        .any(|hit| hit.support != first.support || hit.negative_normal != first.negative_normal)
    {
        return Err("ambiguous coincident or tangent boundary hits".into());
    }
    if first.support.len() == 3 {
        return if hits.len() == 1 {
            Ok(())
        } else {
            Err("coincident independent triangle interiors".into())
        };
    }

    // Split the projected tangent circle at every incident edge ray.
    let mut rays: Vec<_> = hits
        .iter()
        .flat_map(|hit| &hit.vertices)
        .map(|vertex| difference(vertex, point))
        .filter(|ray| !ray.iter().all(Zero::is_zero))
        .collect();
    let mut sort_error = None;
    rays.sort_by(|a, b| match angle_order(a, b) {
        Ok(order) => order,
        Err(error) => {
            sort_error = Some(error);
            Ordering::Equal
        }
    });
    if let Some(error) = sort_error {
        return Err(error);
    }
    let mut unique = Vec::<Point>::new();
    for ray in rays {
        match unique.last() {
            Some(previous) if angle_order(previous, &ray)? == Ordering::Equal => {}
            _ => unique.push(ray),
        }
    }
    if unique.len() < 2 {
        return Err("ambiguous projected boundary fan".into());
    }
    work.sectors += unique.len() * hits.len();
    if work.sectors > MAX_SECTOR_TESTS {
        return Err("boundary fan sector budget exceeded".into());
    }
    for (index, a) in unique.iter().enumerate() {
        let b = &unique[(index + 1) % unique.len()];
        let cross_ab = cross(a, b)?;
        let direction = if cross_ab.is_zero() {
            [-&a[1], a[0].clone()]
        } else {
            let sum = [&a[0] + &b[0], &a[1] + &b[1]];
            if cross_ab.is_positive() {
                sum
            } else {
                sum.map(|v| -v)
            }
        };
        let mut covers = 0;
        for hit in hits {
            let mut covered = true;
            for edge in &hit.constraints {
                let side = cross(edge, &direction)?;
                if side.is_zero() || side.is_negative() != hit.negative_area {
                    covered = false;
                    break;
                }
            }
            covers += usize::from(covered);
        }
        if covers != 1 {
            return Err("ambiguous tangent, folded or overlapping projected boundary fan".into());
        }
    }
    Ok(())
}

fn line_intervals(
    mesh: &ObjMesh,
    probe: &Probe<'_>,
    work: &mut Work,
) -> Result<Vec<[Rat; 2]>, String> {
    let axis = probe.axis;
    let transverse = match axis {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    };
    let point = probe.at.map(rat);
    let mut events = BTreeMap::<Rat, Vec<Hit>>::new();
    let mut exact_positions = HashMap::<usize, [Rat; 3]>::new();
    for triangle in &mesh.triangles {
        let positions = triangle.map(|vertex| mesh.positions[vertex]);
        if transverse.iter().zip(probe.at).any(|(&axis, value)| {
            positions.iter().all(|p| value < p[axis]) || positions.iter().all(|p| value > p[axis])
        }) {
            continue;
        }
        work.exact += 1;
        if work.exact > MAX_EXACT_TRIANGLE_TESTS {
            return Err("exact candidate triangle budget exceeded".into());
        }
        for vertex in triangle {
            if let std::collections::hash_map::Entry::Vacant(entry) = exact_positions.entry(*vertex)
            {
                let [x, y, z] = mesh.positions[*vertex].map(rat);
                entry.insert([bounded(x)?, bounded(y)?, bounded(z)?]);
            }
        }
        let xyz = triangle.map(|vertex| &exact_positions[&vertex]);
        let projected = xyz.map(|p| transverse.map(|index| p[index].clone()));
        let [a, b, c] = &projected;
        let edges = [(b, c), (c, a), (a, b)];
        let area = orient(a, b, c)?;
        if area.is_zero() {
            match [(a, b), (b, c), (c, a)].into_iter().find(|(p, q)| p != q) {
                Some((p, q)) if !orient(p, q, &point)?.is_zero() => continue,
                _ => return Err("probe lies in a coplanar triangle boundary".into()),
            }
        }
        let negative_area = area.is_negative();
        let weights = [
            orient(b, c, &point)?,
            orient(c, a, &point)?,
            orient(a, b, &point)?,
        ];
        if weights
            .iter()
            .any(|w| !w.is_zero() && w.is_negative() != negative_area)
        {
            continue;
        }
        let numerator: Rat = weights.iter().zip(xyz).map(|(w, p)| w * &p[axis]).sum();
        let depth = bounded(numerator / area)?;
        let mut support = Vec::new();
        let mut constraints = Vec::new();
        for ((vertex, weight), (start, end)) in triangle.iter().zip(weights).zip(edges) {
            if weight.is_zero() {
                constraints.push(difference(end, start));
            } else {
                support.push(*vertex);
            }
        }
        support.sort_unstable();
        events.entry(depth).or_default().push(Hit {
            support,
            negative_normal: negative_area != (axis == 1),
            vertices: projected,
            constraints,
            negative_area,
        });
    }
    let mut intervals = Vec::new();
    let mut start = None;
    for (depth, hits) in events {
        check_fan(&hits, &point, work)?;
        if hits[0].negative_normal {
            if start.replace(depth).is_some() {
                return Err("probe boundaries do not alternate proper entry and exit".into());
            }
        } else {
            let lower = start
                .take()
                .ok_or("probe exits before entering: inverted or overlapping solid")?;
            intervals.push([lower, depth]);
            if intervals.len() > MAX_INTERVALS {
                return Err("actual material interval budget exceeded".into());
            }
        }
    }
    if start.is_some() {
        return Err("probe has an unmatched material entry".into());
    }
    Ok(intervals)
}

/// Audit exact material depths and boundary orientation along bounded world-space probes.
pub fn check_material_intervals(
    mesh: &ObjMesh,
    options: &Value,
    batched: bool,
) -> Result<Value, String> {
    let (tolerance, probes) = probes(options, batched)?;
    audit(mesh, tolerance, &probes, batched)
}

/// Validate the complete material request before reading its OBJ.
pub fn check_material_intervals_path(
    path: &Path,
    options: &Value,
    batched: bool,
) -> Result<Value, String> {
    let (tolerance, probes) = probes(options, batched)?;
    audit(&read_obj(path)?, tolerance, &probes, batched)
}

fn audit(
    mesh: &ObjMesh,
    tolerance: f64,
    probes: &[Probe<'_>],
    batched: bool,
) -> Result<Value, String> {
    if mesh.triangles.len() > MAX_TRIANGLES {
        return Err("material query triangle budget exceeded".into());
    }
    if mesh.triangles.len() * probes.len() > MAX_PROBE_TRIANGLE_TESTS {
        return Err("probe/triangle test budget exceeded".into());
    }
    let topology = check_obj(mesh, None)?;
    if topology["ok"] != true
        || topology["topology"]["closed"] != true
        || topology["topology"]["consistently_oriented"] != true
    {
        return Err(
            "material queries require a closed, consistently oriented, nondegenerate manifold OBJ"
                .into(),
        );
    }
    require_positive_volume(mesh)?;
    let tolerance_exact = rat(tolerance);
    let mut work = Work::default();
    let mut results = Map::new();
    let mut ok = true;
    for probe in probes {
        let actual = line_intervals(mesh, probe, &mut work)?;
        let reported: Vec<_> = actual
            .iter()
            .map(|[lo, hi]| {
                [
                    lo.to_f64().expect("bounded depth"),
                    hi.to_f64().expect("bounded depth"),
                ]
            })
            .collect();
        let endpoints = reported.iter().flatten();
        if endpoints
            .clone()
            .zip(endpoints.skip(1))
            .any(|(left, right)| left >= right)
        {
            return Err("nearest f64 depths collapse a material interval or separating gap".into());
        }
        let mut item = json!({"axis": (["X", "Y", "Z"][probe.axis]), "at": probe.at, "actual": reported, "ok": true});
        if let Some(expected) = &probe.expected {
            let matches = actual.len() == expected.len()
                && actual
                    .iter()
                    .flatten()
                    .zip(expected.iter().flatten())
                    .all(|(got, wanted)| (got - rat(*wanted)).abs() <= tolerance_exact);
            item["expected"] = json!(expected);
            item["ok"] = json!(matches);
            ok &= matches;
        }
        results.insert(probe.name.into(), item);
    }
    let mut report = json!({
        "ok": ok, "tolerance": tolerance, "probes": results,
        "self_intersections": "not_checked", "orientation": "checked_along_probes_only"
    });
    if batched {
        let batches: Vec<_> = probes
            .chunks(MAX_PROBES)
            .enumerate()
            .map(|(index, batch)| {
                json!({
                    "index": index,
                    "probe_names": batch.iter().map(|probe| probe.name).collect::<Vec<_>>(),
                    "probe_count": batch.len(),
                    "ok": batch.iter().all(|probe| report["probes"][probe.name]["ok"] == true)
                })
            })
            .collect();
        report["batch_size"] = json!(MAX_PROBES);
        report["batch_count"] = json!(batches.len());
        report["probe_count"] = json!(probes.len());
        report["batches"] = json!(batches);
    }
    Ok(report)
}
