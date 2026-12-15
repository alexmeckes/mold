use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

const MAX_INSTANCES: usize = 1024;
const MAX_DRAWN_TRIANGLES: u64 = 500_000;
const MAX_DRAWN_COORDINATE: f64 = 1e30;
const MAX_DISTANCES: usize = 256;
const SIDES: [&str; 2] = ["min", "max"];

fn finite_number(value: &Value) -> Option<f64> {
    let number = value.as_f64().filter(|number| number.is_finite())?;
    if let Some(integer) = value.as_i64() {
        (number as i128 == i128::from(integer)).then_some(number)
    } else if let Some(integer) = value.as_u64() {
        (number as u128 == u128::from(integer)).then_some(number)
    } else {
        Some(number)
    }
}

fn object(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn bounds(value: &Value) -> Result<[[f64; 3]; 2], String> {
    if !object(value, &SIDES) {
        return Err("Each instance bounds requires exactly min and max".into());
    }
    let vector = |side| -> Result<[f64; 3], String> {
        let [x, y, z] = value[side]
            .as_array()
            .and_then(|v| <&[Value; 3]>::try_from(v.as_slice()).ok())
            .ok_or("Bounds require three finite coordinates")?;
        let number =
            |value| finite_number(value).ok_or("expected a finite number representable as f64");
        Ok([number(x)?, number(y)?, number(z)?])
    };
    let low = vector("min")?;
    let high = vector("max")?;
    if low.iter().zip(high).any(|(&lo, hi)| lo > hi) {
        return Err("Bounds min must not exceed max".into());
    }
    Ok([low, high])
}

fn instances<'a>(value: &'a Value, label: &str) -> Result<BTreeMap<&'a str, &'a Value>, String> {
    let items = value["instances"]
        .as_array()
        .filter(|items| items.len() <= MAX_INSTANCES)
        .ok_or_else(|| format!("{label} requires a bounded drawn instance list"))?;
    let mut result = BTreeMap::new();
    let missing = || format!("{label} has missing or ambiguous drawn instance names");
    for item in items {
        let name = item["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .ok_or_else(missing)?;
        if result.insert(name, item).is_some() {
            return Err(missing());
        }
    }
    if result.is_empty() {
        return Err(format!("{label} has no drawn instances"));
    }
    Ok(result)
}

fn endpoint(value: &Value) -> Result<(&str, usize), String> {
    let error = "Distance endpoints require [piece_name, min|max]";
    let [name, side] = value
        .as_array()
        .and_then(|values| <&[Value; 2]>::try_from(values.as_slice()).ok())
        .ok_or(error)?;
    let name = name
        .as_str()
        .filter(|name| (1..=256).contains(&name.chars().count()))
        .ok_or(error)?;
    let side = match side.as_str() {
        Some("min") => 0,
        Some("max") => 1,
        _ => return Err(error.into()),
    };
    Ok((name, side))
}

fn quoted(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut result = String::from(quote);
    for character in value.chars() {
        match character {
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            ch if ch == quote || ch == '\\' => {
                result.push('\\');
                result.push(ch);
            }
            ch if ch.is_control() => result.push_str(&format!("\\x{:02x}", u32::from(ch))),
            ch => result.push(ch),
        }
    }
    result.push(quote);
    result
}

fn python_float(value: f64) -> String {
    let debug = format!("{value:?}");
    if let Some((mantissa, exponent)) = debug.split_once('e')
        && let Ok(exponent) = exponent.parse::<i32>()
    {
        return format!("{mantissa}e{exponent:+03}");
    }
    debug
}

fn issue_repr(value: &Value) -> String {
    match value {
        Value::String(text) => quoted(text),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(issue_repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(fields) => {
            let mut keys: Vec<_> = ["node", "code", "count"]
                .into_iter()
                .filter(|key| fields.contains_key(*key))
                .collect();
            keys.extend(
                fields
                    .keys()
                    .map(String::as_str)
                    .filter(|key| !["node", "code", "count"].contains(key)),
            );
            let items = keys
                .into_iter()
                .map(|key| format!("{}: {}", quoted(key), issue_repr(&fields[key])));
            format!("{{{}}}", items.collect::<Vec<_>>().join(", "))
        }
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        Value::Number(_) => value.to_string(),
    }
}

enum TriangleLimit<'a> {
    Native(u64),
    Decimal(&'a str),
}

impl TriangleLimit<'_> {
    fn exceeded_by(&self, actual: u64) -> bool {
        match self {
            Self::Native(limit) => actual > *limit,
            Self::Decimal(limit) => {
                let actual = actual.to_string();
                (actual.len(), actual.as_str()) > (limit.len(), *limit)
            }
        }
    }
}

fn triangle_limit(value: &Value) -> Result<TriangleLimit<'_>, String> {
    if let Some(limit) = value.as_u64() {
        return Ok(TriangleLimit::Native(limit));
    }
    // Keep decimal integers wider than the JSON transport's u64 range exact.
    if object(value, &["integer"])
        && let Some(decimal) = value["integer"].as_str()
        && !decimal.is_empty()
        && decimal.bytes().all(|byte| byte.is_ascii_digit())
        && (decimal.len() == 1 || !decimal.starts_with('0'))
    {
        return Ok(TriangleLimit::Decimal(decimal));
    }
    Err("max_triangles must be a nonnegative integer".into())
}

struct Policy<'a> {
    tolerance: Option<f64>,
    bounds: Option<&'a Map<String, Value>>,
    distances: &'a [Value],
    closed_outward: bool,
    max_triangles: Option<TriangleLimit<'a>>,
}

fn policy(specification: &Value) -> Result<Policy<'_>, String> {
    if !specification.as_object().is_some_and(|fields| {
        !fields.is_empty()
            && fields.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "bounds" | "tolerance" | "closed_outward" | "max_triangles" | "distances"
                )
            })
    }) {
        return Err("export_checks requires bounds/tolerance/closed_outward/max_triangles/distances fields only".into());
    }
    let tolerance = specification
        .get("tolerance")
        .map(|value| {
            let value =
                finite_number(value).ok_or("expected a finite number representable as f64")?;
            if value < 0.0 {
                return Err("export_checks tolerance must be nonnegative metres");
            }
            Ok(value)
        })
        .transpose()?;
    let bounds = specification
        .get("bounds")
        .map(|value| {
            if tolerance.is_none() {
                return Err("Explicit bounds require an explicit tolerance in metres");
            }
            value
                .as_object()
                .filter(|bounds| !bounds.is_empty())
                .ok_or("bounds must map every expected instance name to min/max vectors")
        })
        .transpose()?;
    let distances = specification
        .get("distances")
        .map(|value| {
            if tolerance.is_none() {
                return Err("Distances require an explicit tolerance in metres");
            }
            value
                .as_array()
                .filter(|items| items.len() <= MAX_DISTANCES)
                .map(Vec::as_slice)
                .ok_or("distances must be a list of at most 256 assertions")
        })
        .transpose()?
        .unwrap_or_default();
    let closed_outward = specification
        .get("closed_outward")
        .map(|value| value.as_bool().ok_or("closed_outward must be boolean"))
        .transpose()?
        .unwrap_or(false);
    let max_triangles = specification
        .get("max_triangles")
        .map(triangle_limit)
        .transpose()?;
    Ok(Policy {
        tolerance,
        bounds,
        distances,
        closed_outward,
        max_triangles,
    })
}

/// Compare decoded world-space GLB instance evidence with authored assembly policy.
pub fn check_assembly(
    decoded: &Value,
    specification: &Value,
    measurements: &Value,
) -> Result<Value, String> {
    if decoded["coordinate_system"] != "native_z_up_metres" || decoded["ok"] != true {
        return Err(format!(
            "Decoded GLB failed static triangle audit: {}",
            issue_repr(&decoded["issues"])
        ));
    }
    let actual = instances(decoded, "GLB")?;
    let native = instances(measurements, "Native assembly")?;
    if actual.keys().ne(native.keys()) {
        return Err("GLB instance names differ from retained native assembly".into());
    }
    let policy = policy(specification)?;
    if let Some(expected) = policy.bounds
        && (expected.len() != actual.len()
            || !actual.keys().all(|name| expected.contains_key(*name)))
    {
        return Err("Expected bounds must name exactly every drawn GLB instance".into());
    }
    let mut errors = Vec::new();
    let mut pieces = Map::new();
    let mut actual_bounds = BTreeMap::new();
    // Error order follows the decoded scene traversal.
    for item in decoded["instances"]
        .as_array()
        .expect("validated instance list")
    {
        let name = item["name"].as_str().expect("validated instance name");
        let represented = bounds(&item["bounds"])?;
        if represented
            .iter()
            .flatten()
            .any(|value| value.abs() > MAX_DRAWN_COORDINATE)
        {
            return Err(
                "GLB drawn instance bounds exceed the represented coordinate budget".into(),
            );
        }
        let mut piece = json!({"bounds": item["bounds"], "counts": item["counts"]});
        if let Some(tolerance) = policy.tolerance {
            let target = policy
                .bounds
                .map_or(&native[name]["bounds"], |expected| &expected[name]);
            let error = represented
                .into_iter()
                .flatten()
                .zip(bounds(target)?.into_iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f64, f64::max);
            piece["expected_bounds"] = target.clone();
            piece["max_bounds_error_metres"] = json!(error);
            if error > tolerance {
                errors.push(format!("{name}: bounds differ beyond explicit tolerance"));
            }
        }
        if policy.closed_outward {
            let outward = item["counts"]["closed_outward"]
                .as_bool()
                .ok_or("GLB instance is missing a closed outward result")?;
            piece["closed_outward"] = json!(outward);
            piece["signed_volume"] = item["counts"]
                .get("signed_volume")
                .ok_or("GLB instance is missing a signed volume result")?
                .clone();
            if !outward {
                errors.push(format!("{name}: GLB is not a closed outward manifold"));
            }
        }
        actual_bounds.insert(name, represented);
        pieces.insert(name.into(), piece);
    }
    let mut distances = Vec::new();
    for (index, item) in policy.distances.iter().enumerate() {
        if !object(item, &["axis", "from", "to", "metres"]) {
            return Err("Each distance requires exactly axis/from/to/metres".into());
        }
        let axis = match item["axis"].as_str() {
            Some("x") => 0,
            Some("y") => 1,
            Some("z") => 2,
            _ => return Err("Distance axis must be x, y or z".into()),
        };
        let coordinate = |key: &str| -> Result<f64, String> {
            let (name, side) = endpoint(&item[key])?;
            let represented = actual_bounds.get(name).ok_or_else(|| {
                format!(
                    "Distance assertion {index} names an unknown drawn GLB instance: {}",
                    quoted(name)
                )
            })?;
            Ok(represented[side][axis])
        };
        let start = coordinate("from")?;
        let end = coordinate("to")?;
        let expected =
            finite_number(&item["metres"]).ok_or("Distance metres must be a finite f64 number")?;
        let tolerance = policy
            .tolerance
            .expect("distances require explicit tolerance");
        let value = end - start;
        let signed_error = value - expected;
        let error = signed_error.abs();
        let passed = error <= tolerance;
        distances.push(json!({
            "axis": item["axis"], "from": item["from"], "to": item["to"],
            "expected_metres": expected, "actual_metres": value,
            "error_metres": error, "signed_error_metres": signed_error, "ok": passed,
        }));
        if !passed {
            let axis = item["axis"].as_str().expect("validated axis");
            errors.push(format!(
                "distance assertion {index} on {axis}: {} to {} measured {} m, expected {} m within {} m",
                issue_repr(&item["from"]), issue_repr(&item["to"]),
                python_float(value), python_float(expected), python_float(tolerance)
            ));
        }
    }
    let count = decoded["counts"]
        .get("drawn_triangles")
        .map(|value| {
            value
                .as_u64()
                .filter(|count| *count <= MAX_DRAWN_TRIANGLES)
                .ok_or("GLB drawn triangle count exceeds the decoded scene budget")
        })
        .transpose()?;
    if let Some(limit) = policy.max_triangles {
        let count = count.ok_or("GLB report is missing the drawn triangle count")?;
        if limit.exceeded_by(count) {
            errors.push("GLB exceeds max_triangles".into());
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "Assembly export checks failed: {}",
            errors.join("; ")
        ));
    }
    Ok(json!({
        "ok": true, "coordinate_system": decoded["coordinate_system"],
        "bounds_reference": if policy.bounds.is_some() { "explicit" } else { "retained_native" },
        "policy": specification, "counts": decoded["counts"], "instances": pieces,
        "distances": distances,
    }))
}
