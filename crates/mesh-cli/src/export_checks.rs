//! Read-only CPU diagnostics of exported binary64 geometry. No mesh import or GPU.
use crate::Result;
use mesh_model::export_checks as checks;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf};

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Checker {
    Glb,
    Field,
    Assembly,
    ReadObj,
    Obj,
    Landmarks,
    SelfIntersections,
    PositiveVolume,
    Panels,
    BoxUnion,
    BoxDifference,
    ExtrudedProfile,
    PlaneCappedProfile,
    MaterialIntervals,
    MaterialIntervalsBatched,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportCheckRequest {
    pub checker: Checker,
    pub path: Option<PathBuf>,
    pub mesh: Option<checks::ObjMesh>,
    #[serde(default = "empty_options")]
    pub options: Value,
}
fn empty_options() -> Value {
    json!({})
}

pub(crate) fn execute(request: ExportCheckRequest) -> Result<Value> {
    let ExportCheckRequest {
        checker,
        path,
        mesh,
        options,
    } = request;
    if !options.is_object() {
        return Err("options must be an object".into());
    }
    if matches!(checker, Checker::Field | Checker::Assembly) {
        if path.is_some() || mesh.is_some() {
            return Err(
                "field and assembly checks take evidence in options, not path or mesh".into(),
            );
        }
        let fields = options.as_object().unwrap();
        let (required, optional): (&[&str], &[&str]) = match checker {
            Checker::Field => (&["snapshot"], &["max_error"]),
            Checker::Assembly => (&["decoded", "specification", "measurements"], &[]),
            _ => unreachable!(),
        };
        if required.iter().any(|key| !fields.contains_key(*key))
            || fields
                .keys()
                .any(|key| !required.contains(&key.as_str()) && !optional.contains(&key.as_str()))
        {
            return Err("unknown or missing geometry check options".into());
        }
        let report = match checker {
            Checker::Field => checks::check_field(
                &options["snapshot"],
                options.get("max_error").filter(|v| !v.is_null()),
            )?,
            Checker::Assembly => checks::check_assembly(
                &options["decoded"],
                &options["specification"],
                &options["measurements"],
            )?,
            _ => unreachable!(),
        };
        return Ok(envelope(report));
    }
    if path.is_some() == mesh.is_some() {
        return Err("provide exactly one of path or mesh".into());
    }
    if matches!(checker, Checker::Glb) {
        if !options.as_object().unwrap().is_empty() {
            return Err("glb options must be empty".into());
        }
        return Ok(envelope(checks::check_glb(
            path.as_deref().ok_or("glb requires path")?,
        )?));
    }
    let allowed: Option<&[&str]> = match checker {
        Checker::ReadObj | Checker::SelfIntersections | Checker::PositiveVolume => Some(&[]),
        Checker::Obj => Some(&["expected"]),
        _ => None,
    };
    if let Some(allowed) = allowed {
        for key in options.as_object().unwrap().keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(format!("unknown checker option {key}").into());
            }
        }
    }
    let material = matches!(
        checker,
        Checker::MaterialIntervals | Checker::MaterialIntervalsBatched
    );
    let report = if material && path.is_some() {
        checks::check_material_intervals_path(
            path.as_deref().unwrap(),
            &options,
            matches!(checker, Checker::MaterialIntervalsBatched),
        )?
    } else if matches!(checker, Checker::Landmarks) && path.is_some() {
        checks::check_landmarks_path(path.as_deref().unwrap(), &options)?
    } else {
        let parsed = match (path, mesh) {
            (Some(path), None) => checks::read_obj(&path),
            (None, Some(mesh)) => mesh.validate().map(|()| mesh),
            _ => unreachable!(),
        };
        if matches!(checker, Checker::PlaneCappedProfile) {
            checks::check_plane_capped_profile_with_error(
                parsed.as_ref().map_err(String::as_str),
                &options,
            )?
        } else {
            let mesh = parsed?;
            match checker {
                Checker::ReadObj => serde_json::to_value(mesh)?,
                Checker::Obj => {
                    checks::check_obj(&mesh, options.get("expected").filter(|v| !v.is_null()))?
                }
                Checker::Landmarks => checks::check_landmarks(&mesh, &options)?,
                Checker::SelfIntersections => checks::check_self_intersections(&mesh)?,
                Checker::PositiveVolume => {
                    if !(1..=100_000).contains(&mesh.triangles.len()) {
                        return Err("Exact volume audit requires 1..100000 triangles".into());
                    }
                    checks::require_positive_volume(&mesh)?;
                    json!({"ok":true,"predicate":"positive_exact_net_signed_volume","arithmetic":"bounded exact rationals of represented f64 coordinates"})
                }
                Checker::Panels => checks::check_panels(&mesh, &options)?,
                Checker::BoxUnion => checks::check_box_union(&mesh, &options)?,
                Checker::BoxDifference => checks::check_box_difference(&mesh, &options)?,
                Checker::ExtrudedProfile => checks::check_extruded_profile(&mesh, &options)?,
                Checker::MaterialIntervals | Checker::MaterialIntervalsBatched => {
                    checks::check_material_intervals(
                        &mesh,
                        &options,
                        matches!(checker, Checker::MaterialIntervalsBatched),
                    )?
                }
                Checker::PlaneCappedProfile | Checker::Glb | Checker::Field | Checker::Assembly => {
                    unreachable!()
                }
            }
        }
    };
    Ok(envelope(report))
}

fn envelope(report: Value) -> Value {
    json!({"report":report,"executor":"cpu_export_diagnostic","read_only":true,"published":false})
}

pub(crate) fn standalone() -> Result<()> {
    const MAX_INPUT: u64 = 64 * 1024 * 1024;
    let mut input = String::new();
    let result = (|| -> Result<Value> {
        std::io::stdin()
            .take(MAX_INPUT + 1)
            .read_to_string(&mut input)?;
        if input.len() as u64 > MAX_INPUT {
            return Err("verification input exceeds 64 MiB".into());
        }
        let value = checks::json_input::parse_lossless(&input)?;
        execute(serde_json::from_value(value)?)
    })();
    let response = match result {
        Ok(value) => crate::protocol::success_response(value),
        Err(error) => {
            json!({"ok":false,"error":error.to_string(),"diagnostic":crate::protocol::diagnostic(error.as_ref())})
        }
    };
    println!("{}", serde_json::to_string(&response)?);
    Ok(())
}

/// Preserve integer-valued scale requests before serde can round them to f64.
pub(crate) fn lossless_scale<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<f64, D::Error> {
    use serde::de::Error;
    let value = Value::deserialize(deserializer)?;
    let scale = value
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| D::Error::custom("Measurement: expected finite lossless f64 number"))?;
    let exact = if let Some(v) = value.as_i64() {
        scale as i128 == i128::from(v)
    } else if let Some(v) = value.as_u64() {
        scale as u128 == u128::from(v)
    } else {
        true
    };
    if !exact {
        return Err(D::Error::custom(
            "Measurement: expected finite lossless f64 number",
        ));
    }
    Ok(scale)
}

/// Compact option discovery; each checker also validates its own bounded contract.
pub(crate) fn contracts() -> Value {
    json!({
        "obj":{"required":[],"optional":["expected"],"input":"path or mesh"},
        "read_obj":{"required":[],"optional":[],"input":"path or mesh"},
        "self_intersections":{"required":[],"optional":[],"input":"path or mesh"},
        "positive_volume":{"required":[],"optional":[],"input":"path or mesh","scope":"positive exact net signed volume; use alongside closed topology and contact checks"},
        "landmarks":{"required":["points","tolerance"],"optional":["cover_all"],"input":"path or mesh"},
        "panels":{"required":["vertices","faces","tolerance"],"optional":[],"input":"path or mesh"},
        "box_union":{"required":["boxes","tolerance"],"optional":["grid_panels"],"input":"path or mesh"},
        "box_difference":{"required":["boxes","cutters","tolerance"],"optional":["grid_panels"],"input":"path or mesh"},
        "extruded_profile":{"required":["outer","holes","axis","interval","tolerance"],"optional":["grid_panels"],"input":"path or mesh"},
        "plane_capped_profile":{"required":["outer","holes","lower","upper","tolerance"],"optional":["max_triangles","coordinate_bound","max_rounding_error"],"input":"path or mesh"},
        "material_intervals":{"required":["probes","tolerance"],"optional":["probe_order"],"input":"path or mesh"},
        "material_intervals_batched":{"required":["probes","tolerance"],"optional":["probe_order"],"input":"path or mesh"},
        "glb":{"required":[],"optional":[],"input":"path only"},
        "field":{"required":["snapshot"],"optional":["max_error"],"input":"options only; supplied snapshot"},
        "assembly":{"required":["decoded","specification","measurements"],"optional":[],"input":"options only; supplied decoded GLB and retained measurements"}
    })
}
