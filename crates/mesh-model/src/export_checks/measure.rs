use std::fmt;

use serde_json::{Map, Value, json};

use super::material_intervals::ordered_fields;
use super::{Rat, rat};

const TOPOLOGY_GATES: [&str; 3] = ["components", "euler_characteristic", "boundary_loop_count"];

/// An invalid measurement request or a failed authored gate.
#[derive(Debug)]
pub struct MeasurementError {
    pub message: String,
    pub diagnostic: Option<Value>,
}

impl fmt::Display for MeasurementError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MeasurementError {}

fn invalid(message: &str) -> MeasurementError {
    MeasurementError {
        message: format!("Measurement: {message}"),
        diagnostic: None,
    }
}

fn require(condition: bool, message: &str) -> Result<(), MeasurementError> {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

fn gate(
    condition: bool,
    message: &str,
    check: &str,
    actual: &Value,
    expected: &Value,
    error: Option<f64>,
) -> Result<(), MeasurementError> {
    if condition {
        return Ok(());
    }
    let mut detail = format!("{{\"actual\":{actual},\"expected\":{expected}");
    let mut diagnostic = json!({
        "code": "measurement_failed", "check": check, "actual": actual, "expected": expected
    });
    if let Some(error) = error {
        diagnostic["error"] = json!(error);
        let display = if error.is_infinite() {
            "Infinity".into()
        } else {
            json!(error).to_string()
        };
        detail.push_str(&format!(",\"error\":{display}"));
    }
    detail.push('}');
    Err(MeasurementError {
        message: format!("Measurement: {message} ({check}: {detail})"),
        diagnostic: Some(diagnostic),
    })
}

fn number(value: &Value) -> Result<f64, MeasurementError> {
    let error = || invalid("expected finite lossless f64 number");
    let result = value
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(error)?;
    if let Some(integer) = value.as_i64() {
        require(
            result as i128 == i128::from(integer),
            "expected finite lossless f64 number",
        )?;
    } else if let Some(integer) = value.as_u64() {
        require(
            result as u128 == u128::from(integer),
            "expected finite lossless f64 number",
        )?;
    }
    Ok(result)
}

fn convert(original: f64, scale: f64, to_native: bool) -> Result<f64, MeasurementError> {
    let result = if to_native {
        original / scale
    } else {
        original * scale
    };
    require(result.is_finite(), "expected finite lossless f64 number")?;
    require(
        original == 0.0 || result != 0.0,
        "physical unit conversion underflow",
    )?;
    Ok(result)
}

fn object(value: &Value, required: &[&str], optional: &[&str]) -> Result<(), MeasurementError> {
    require(
        value.as_object().is_some_and(|object| {
            required.iter().all(|key| object.contains_key(*key))
                && object
                    .keys()
                    .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
        }),
        "unknown or missing keys",
    )
}

fn vector(value: &Value) -> Result<[f64; 3], MeasurementError> {
    let [x, y, z] = value
        .as_array()
        .and_then(|values| <&[Value; 3]>::try_from(values.as_slice()).ok())
        .ok_or_else(|| invalid("expected three coordinates"))?;
    Ok([number(x)?, number(y)?, number(z)?])
}

fn convert_vector(
    value: &Value,
    scale: f64,
    to_native: bool,
) -> Result<[f64; 3], MeasurementError> {
    let [x, y, z] = vector(value)?;
    Ok([
        convert(x, scale, to_native)?,
        convert(y, scale, to_native)?,
        convert(z, scale, to_native)?,
    ])
}

fn range(value: &Value, nonnegative: bool) -> Result<(f64, f64), MeasurementError> {
    object(value, &["min", "max"], &[])?;
    let lo = number(&value["min"])?;
    let hi = number(&value["max"])?;
    require(
        lo <= hi && (!nonnegative || lo >= 0.0),
        "invalid finite interval",
    )?;
    Ok((lo, hi))
}

fn finite_nonzero_direction(direction: [f64; 3]) -> bool {
    let max = direction.iter().map(|x| x.abs()).fold(0.0, f64::max);
    if max <= f64::MAX / 2.0 {
        return max > 0.0;
    }
    // Compare the squared norm to the nearest-f64 overflow boundary without
    // rounding an intermediate two-coordinate hypotenuse.
    let midpoint = rat(f64::MAX) + rat(2.0_f64.powi(970));
    let squared: Rat = direction
        .into_iter()
        .map(|x| {
            let x = rat(x);
            &x * &x
        })
        .sum();
    squared < &midpoint * &midpoint
}

fn specification<'a>(
    spec: &'a Value,
    sample_order: Option<&Value>,
) -> Result<Vec<(&'a String, &'a Value)>, MeasurementError> {
    object(
        spec,
        &[],
        &[
            "components",
            "euler_characteristic",
            "boundary_loop_count",
            "max_triangles",
            "volume",
            "bounds",
            "samples",
        ],
    )?;
    require(
        spec.as_object().is_some_and(|object| !object.is_empty()),
        "at least one expectation required",
    )?;
    for key in TOPOLOGY_GATES.into_iter().chain(["max_triangles"]) {
        if let Some(value) = spec.get(key) {
            require(
                value
                    .as_i64()
                    .is_some_and(|value| key == "euler_characteristic" || value >= 0),
                &format!("invalid {key}"),
            )?;
        }
    }
    if let Some(volume) = spec.get("volume") {
        if volume
            .as_object()
            .is_some_and(|object| object.len() == 1 && object.contains_key("outward"))
        {
            require(volume["outward"] == true, "outward must be true")?;
        } else {
            range(volume, false)?;
        }
    }
    if let Some(bounds) = spec.get("bounds") {
        object(bounds, &["min", "max", "tolerance"], &[])?;
        let low = vector(&bounds["min"])?;
        let high = vector(&bounds["max"])?;
        require(
            low.into_iter().zip(high).all(|(a, b)| a <= b),
            "invalid bounds",
        )?;
        require(
            number(&bounds["tolerance"])? >= 0.0,
            "negative bounds tolerance",
        )?;
    }
    let Some(samples) = spec.get("samples") else {
        ordered_fields(&Map::new(), sample_order, "sample_order")
            .map_err(|error| invalid(&error))?;
        return Ok(Vec::new());
    };
    let samples = samples
        .as_object()
        .filter(|samples| samples.len() <= 32)
        .ok_or_else(|| invalid("at most 32 named samples"))?;
    let samples =
        ordered_fields(samples, sample_order, "sample_order").map_err(|error| invalid(&error))?;
    for (name, sample) in &samples {
        require(
            (1..=128).contains(&name.chars().count()),
            "invalid sample name",
        )?;
        require(sample.is_object(), "invalid sample")?;
        if sample["kind"] == "ray" {
            object(
                sample,
                &["kind", "origin", "direction", "hit"],
                &["distance"],
            )?;
            vector(&sample["origin"])?;
            require(
                finite_nonzero_direction(vector(&sample["direction"])?),
                "ray direction must be finite and nonzero",
            )?;
            require(sample["hit"].is_boolean(), "hit must be boolean")?;
            require(
                sample["hit"] == true || sample.get("distance").is_none(),
                "miss cannot expect a distance",
            )?;
        } else {
            object(sample, &["kind", "point", "distance"], &[])?;
            require(sample["kind"] == "nearest", "unknown sample kind")?;
            vector(&sample["point"])?;
        }
        if let Some(distance) = sample.get("distance") {
            range(distance, true)?;
        }
    }
    Ok(samples)
}

fn identity(snapshot: &Value) -> Result<(&str, u64), MeasurementError> {
    let error = || invalid("missing native document/revision identity");
    let document = snapshot["document_id"]
        .as_str()
        .filter(|document| !document.is_empty())
        .ok_or_else(error)?;
    let revision = snapshot["revision"].as_u64().ok_or_else(error)?;
    Ok((document, revision))
}

fn require_field<'a>(object: &'a Value, key: &str) -> Result<&'a Value, MeasurementError> {
    object
        .get(key)
        .ok_or_else(|| invalid(&format!("native response missing {key}")))
}

fn interval_gate(
    actual: f64,
    expected: &Value,
    nonnegative: bool,
    message: &str,
    check: &str,
) -> Result<(), MeasurementError> {
    let (lo, hi) = range(expected, nonnegative)?;
    gate(
        lo <= actual && actual <= hi,
        message,
        check,
        &json!(actual),
        expected,
        Some((lo - actual).max(actual - hi).max(0.0)),
    )
}

/// Evaluate authored physical expectations using one ordinary native snapshot.
/// The caller runs each requested spatial query against the same live document.
pub fn measure(
    snapshot: &Value,
    policy: &Value,
    scale: f64,
    sample_order: Option<&Value>,
    mut query: impl FnMut(Value) -> Result<Value, String>,
) -> Result<Value, MeasurementError> {
    let samples = specification(policy, sample_order)?;
    require(scale.is_finite(), "expected finite lossless f64 number")?;
    require(scale > 0.0, "metres_per_model_unit must be positive")?;
    let snapshot_identity = identity(snapshot)?;
    let mesh = &snapshot["mesh"];
    require(
        mesh.get("vertex_details").is_some(),
        "ordinary mesh inspection required",
    )?;
    let mut result = Map::new();
    for key in [
        "components",
        "euler_characteristic",
        "triangles",
        "boundary_edges",
    ] {
        result.insert(key.into(), require_field(mesh, key)?.clone());
    }
    let loops = mesh["boundary_loops"]
        .as_array()
        .ok_or_else(|| invalid("expected native boundary loops"))?;
    result.insert("boundary_loop_count".into(), json!(loops.len()));
    for key in TOPOLOGY_GATES {
        if let Some(expected) = policy.get(key) {
            let actual = &result[key];
            gate(
                actual == expected,
                &format!("{key} expectation failed"),
                key,
                actual,
                expected,
                None,
            )?;
        }
    }
    if let Some(limit) = policy.get("max_triangles") {
        let actual = &result["triangles"];
        let actual_count = actual
            .as_u64()
            .ok_or_else(|| invalid("expected native triangle count"))?;
        gate(
            actual_count <= limit.as_u64().expect("validated nonnegative limit"),
            "triangle limit exceeded",
            "triangles",
            actual,
            &json!({"max": limit}),
            None,
        )?;
    }
    let signed_volume = require_field(mesh, "signed_volume")?;
    let volume = if signed_volume.is_null() {
        None
    } else {
        // Sequential multiplication keeps the same conversion and underflow gates.
        let first = convert(number(signed_volume)?, scale, false)?;
        let second = convert(first, scale, false)?;
        Some(convert(second, scale, false)?)
    };
    let volume_json = json!(volume);
    if let Some(expected) = policy.get("volume") {
        gate(
            volume.is_some(),
            "signed volume requires a closed native mesh",
            "signed_volume_m3",
            &volume_json,
            expected,
            None,
        )?;
        let volume = volume.expect("closed mesh checked");
        if expected.get("outward").is_some() {
            let triangles = result["triangles"]
                .as_u64()
                .ok_or_else(|| invalid("expected native triangle count"))?;
            gate(
                result["boundary_edges"] == 0 && triangles > 0 && volume > 0.0,
                "outward requires a nonempty closed mesh with positive signed volume",
                "outward",
                &json!({"signed_volume_m3": volume, "boundary_edges": result["boundary_edges"], "triangles": result["triangles"]}),
                expected,
                None,
            )?;
        } else {
            interval_gate(
                volume,
                expected,
                false,
                "signed volume outside interval",
                "signed_volume_m3",
            )?;
        }
    }
    result.insert("signed_volume_m3".into(), volume_json);

    let bounds = require_field(mesh, "bounds")?;
    let bounds_m = if bounds.is_null() {
        Value::Null
    } else {
        json!({"min": convert_vector(&bounds["min"], scale, false)?, "max": convert_vector(&bounds["max"], scale, false)?})
    };
    if let Some(expected) = policy.get("bounds") {
        gate(
            !bounds_m.is_null(),
            "bounds require nonempty mesh",
            "bounds_m",
            &bounds_m,
            expected,
            None,
        )?;
        let mut error: f64 = 0.0;
        for key in ["min", "max"] {
            for (actual, target) in vector(&bounds_m[key])?
                .into_iter()
                .zip(vector(&expected[key])?)
            {
                error = error.max((actual - target).abs());
            }
        }
        gate(
            error <= number(&expected["tolerance"])?,
            "bounds expectation failed",
            "bounds_m",
            &bounds_m,
            expected,
            Some(error),
        )?;
    }
    result.insert("bounds_m".into(), bounds_m);

    let mut evidence = Map::new();
    for (name, sample) in samples {
        let (request, expected_hit) = if sample["kind"] == "ray" {
            let origin = convert_vector(&sample["origin"], scale, true)?;
            (
                json!({"command": "ray_cast", "origin": origin, "direction": sample["direction"]}),
                sample["hit"].clone(),
            )
        } else {
            let point = convert_vector(&sample["point"], scale, true)?;
            (
                json!({"command": "nearest", "point": point}),
                Value::Bool(true),
            )
        };
        let response = query(request).map_err(|message| MeasurementError {
            message,
            diagnostic: None,
        })?;
        require(
            identity(&response)? == snapshot_identity,
            "query belongs to another document/revision",
        )?;
        let mut hit = require_field(&response, "hit")?.clone();
        gate(
            !hit.is_null() == (expected_hit == true),
            &format!("{name}: hit expectation failed"),
            &format!("samples.{name}.hit"),
            &json!(!hit.is_null()),
            &expected_hit,
            None,
        )?;
        if !hit.is_null() {
            let distance = convert(number(&hit["distance"])?, scale, false)?;
            hit["distance_m"] = json!(distance);
            hit["point_m"] = json!(convert_vector(&hit["point"], scale, false)?);
            if let Some(expected) = sample.get("distance") {
                interval_gate(
                    distance,
                    expected,
                    true,
                    &format!("{name}: distance outside interval"),
                    &format!("samples.{name}.distance_m"),
                )?;
            }
        }
        evidence.insert(name.clone(), json!({"kind": sample["kind"], "hit": hit}));
    }
    result.insert("samples".into(), json!(evidence));
    Ok(json!({
        "ok": true, "document_id": snapshot_identity.0, "revision": snapshot_identity.1,
        "metres_per_model_unit": scale, "measurements": result
    }))
}
