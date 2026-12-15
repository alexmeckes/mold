//! Finite correspondence checks of an ordinary sampled-surface snapshot.
use super::hypot;
use crate::sampled_surface::{Expr, MAX_DEPTH, MAX_EVALUATIONS, MAX_NODES, MAX_SAMPLES};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

const MAX_FACES: usize = 32_768;
const MAX_PROBES: usize = 229_376;
const MAX_WORK: usize = 16_000_000;
const WEIGHTS: [[f64; 3]; 7] = [
    [1., 0., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [0.5, 0.5, 0.],
    [0., 0.5, 0.5],
    [0.5, 0., 0.5],
    [1. / 3.; 3],
];

fn error(message: impl std::fmt::Display) -> String {
    format!("Field check: {message}")
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| error(message))
}

fn exact_keys(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.len() == keys.len() && keys.iter().all(|&key| object.contains_key(key))
}

fn object<'a>(
    value: &'a Value,
    keys: &[&str],
    message: &str,
) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .filter(|object| exact_keys(object, keys))
        .ok_or_else(|| error(message))
}

fn array(value: &Value, size: usize) -> Option<&[Value]> {
    value
        .as_array()
        .filter(|array| array.len() == size)
        .map(Vec::as_slice)
}

fn number(value: &Value) -> Result<f64, String> {
    let number = value
        .as_number()
        .ok_or_else(|| error("expected finite f64"))?;
    let float = number
        .as_f64()
        .ok_or_else(|| error("expected lossless finite f64"))?;
    let integer = number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from));
    require(
        float.is_finite() && integer.is_none_or(|original| original == float as i128),
        "expected lossless finite f64",
    )?;
    Ok(float)
}

fn id(value: &Value) -> Result<u64, String> {
    value
        .as_u64()
        .filter(|&id| id > 0)
        .ok_or_else(|| error("expected native u64 entity ID"))
}

fn vector<const N: usize>(value: &Value) -> Result<[f64; N], String> {
    let coordinates = array(value, N).ok_or_else(|| error("invalid coordinate vector"))?;
    let mut result = [0.; N];
    for (component, input) in result.iter_mut().zip(coordinates) {
        *component = number(input)?;
    }
    Ok(result)
}

fn represented_f32(value: f64) -> f64 {
    f64::from(value as f32)
}

fn scalar(value: &Value, parameters: &HashMap<&str, f64>) -> Result<f64, String> {
    let Some(reference) = value.as_object() else {
        return number(value);
    };
    require(
        reference.contains_key("parameter")
            && reference
                .keys()
                .all(|key| matches!(key.as_str(), "parameter" | "scale" | "offset")),
        "unsupported Scalar",
    )?;
    let parameter = reference["parameter"]
        .as_str()
        .and_then(|key| parameters.get(key))
        .ok_or_else(|| error("unknown Scalar parameter"))?;
    let scale = reference
        .get("scale")
        .map(number)
        .transpose()?
        .unwrap_or(1.);
    let offset = reference
        .get("offset")
        .map(number)
        .transpose()?
        .unwrap_or(0.);
    let resolved = parameter * scale + offset;
    require(resolved.is_finite(), "expected lossless finite f64")?;
    Ok(resolved)
}

fn compile(
    value: &Value,
    parameters: &HashMap<&str, f64>,
    nodes: &mut usize,
    depth: usize,
) -> Result<Expr, String> {
    *nodes += 1;
    require(
        *nodes <= MAX_NODES && depth <= MAX_DEPTH,
        "expression node/depth policy exceeded",
    )?;
    let expression = value
        .as_object()
        .ok_or_else(|| error("invalid native expression"))?;
    let op = value["op"].as_str().unwrap_or("");
    match op {
        "u" | "v" => {
            require(
                exact_keys(expression, &["op"]),
                "invalid coordinate expression",
            )?;
            Ok(if op == "u" { Expr::U } else { Expr::V })
        }
        "scalar" => {
            require(
                exact_keys(expression, &["op", "value"]),
                "invalid scalar expression",
            )?;
            Ok(Expr::Scalar {
                value: scalar(&value["value"], parameters)?,
            })
        }
        "add" | "sub" | "mul" | "div" => {
            require(
                exact_keys(expression, &["op", "left", "right"]),
                "invalid binary expression",
            )?;
            let left = Box::new(compile(&value["left"], parameters, nodes, depth + 1)?);
            let right = Box::new(compile(&value["right"], parameters, nodes, depth + 1)?);
            Ok(match op {
                "add" => Expr::Add { left, right },
                "sub" => Expr::Sub { left, right },
                "mul" => Expr::Mul { left, right },
                _ => Expr::Div { left, right },
            })
        }
        "sin" | "cos" | "exp" => {
            require(
                exact_keys(expression, &["op", "arg"]),
                "unknown native expression",
            )?;
            let arg = Box::new(compile(&value["arg"], parameters, nodes, depth + 1)?);
            Ok(match op {
                "sin" => Expr::Sin { arg },
                "cos" => Expr::Cos { arg },
                _ => Expr::Exp { arg },
            })
        }
        _ => Err(error("unknown native expression")),
    }
}

struct Domain {
    lo: f64,
    hi: f64,
    segments: usize,
    periodic: bool,
}

impl Domain {
    fn parse(value: &Value, parameters: &HashMap<&str, f64>) -> Result<Self, String> {
        let domain = object(value, &["range", "segments", "periodic"], "invalid domain")?;
        let range = array(&domain["range"], 2).ok_or_else(|| error("invalid domain range"))?;
        let lo = scalar(&range[0], parameters)?;
        let hi = scalar(&range[1], parameters)?;
        let periodic = domain["periodic"]
            .as_bool()
            .ok_or_else(|| error("invalid domain segments/periodicity"))?;
        let segments = domain["segments"]
            .as_u64()
            .filter(|n| ((if periodic { 3 } else { 1 })..=256).contains(n))
            .ok_or_else(|| error("invalid domain segments/periodicity"))?
            as usize;
        require(
            lo < hi && (hi - lo).is_finite(),
            "finite increasing domain required",
        )?;
        Ok(Self {
            lo,
            hi,
            segments,
            periodic,
        })
    }

    fn at(&self, fraction: f64) -> f64 {
        if fraction == 0. {
            self.lo
        } else if fraction == 1. {
            self.hi
        } else {
            self.lo + (self.hi - self.lo) * fraction
        }
    }
}

struct Field<'a> {
    name: &'a str,
    domains: [Domain; 2],
    expressions: [Expr; 3],
    coordinate_bound: f64,
    flipped: bool,
    material: u64,
    face_count: usize,
    probe_count: usize,
}

impl<'a> Field<'a> {
    fn parse(program: &'a Value) -> Result<Self, String> {
        let program = object(
            program,
            &["version", "parameters", "steps"],
            "ordinary stored program required",
        )?;
        require(
            program["version"].as_u64() == Some(1),
            "unsupported program version",
        )?;
        let steps = array(&program["steps"], 1)
            .filter(|steps| steps[0].is_object())
            .ok_or_else(|| error("exactly one sampled_surface step required"))?;
        let step = object(
            &steps[0],
            &["name", "action"],
            "invalid native program step",
        )?;
        let action_error = "ordinary sampled_surface action required";
        let name = step["name"]
            .as_str()
            .filter(|name| (1..=128).contains(&name.chars().count()))
            .ok_or_else(|| error(action_error))?;
        let action = object(&step["action"], &["kind", "params"], action_error)?;
        require(action["kind"] == "sampled_surface", action_error)?;
        let parameters = program["parameters"]
            .as_object()
            .filter(|p| p.len() <= 64)
            .ok_or_else(|| error("invalid parameter declarations"))?;
        let mut values = HashMap::new();
        for (key, declaration) in parameters {
            require(
                (1..=128).contains(&key.chars().count()),
                "invalid named parameter",
            )?;
            let declaration = object(
                declaration,
                &["value", "min", "max"],
                "invalid named parameter",
            )?;
            let val = number(&declaration["value"])?;
            let lo = number(&declaration["min"])?;
            let hi = number(&declaration["max"])?;
            require(lo <= val && val <= hi, "parameter outside declared range")?;
            values.insert(key.as_str(), val);
        }
        let params = object(
            &action["params"],
            &[
                "u",
                "v",
                "position",
                "orientation",
                "coordinate_bound",
                "max_rounding_error",
                "material",
            ],
            "invalid sampled_surface params",
        )?;
        let domains = [
            Domain::parse(&params["u"], &values)?,
            Domain::parse(&params["v"], &values)?,
        ];
        let coordinate_bound = scalar(&params["coordinate_bound"], &values)?;
        let rounding = scalar(&params["max_rounding_error"], &values)?;
        require(
            coordinate_bound > 0. && rounding >= 0.,
            "invalid precision bounds",
        )?;
        let material = params["material"]
            .as_u64()
            .filter(|&n| u32::try_from(n).is_ok())
            .ok_or_else(|| error("invalid orientation/material"))?;
        let flipped = match params["orientation"].as_str() {
            Some("u_cross_v") => false,
            Some("v_cross_u") => true,
            _ => return Err(error("invalid orientation/material")),
        };
        let expressions = array(&params["position"], 3)
            .ok_or_else(|| error("three native expressions required"))?;
        let mut nodes = 0;
        let expressions = [
            compile(&expressions[0], &values, &mut nodes, 1)?,
            compile(&expressions[1], &values, &mut nodes, 1)?,
            compile(&expressions[2], &values, &mut nodes, 1)?,
        ];
        let [nu, nv] = domains.each_ref().map(|d| d.segments);
        let samples = (nu + 1) * (nv + 1);
        let face_count = 2 * nu * nv;
        let probe_count = face_count * WEIGHTS.len();
        require(
            samples <= MAX_SAMPLES && samples * nodes <= MAX_EVALUATIONS,
            "native sample/work policy exceeded",
        )?;
        require(
            face_count <= MAX_FACES && probe_count <= MAX_PROBES && probe_count * nodes <= MAX_WORK,
            "finite probe/work policy exceeded; no coarser fallback",
        )?;
        Ok(Self {
            name,
            domains,
            expressions,
            coordinate_bound,
            flipped,
            material,
            face_count,
            probe_count,
        })
    }
}

type Grid = [usize; 2];
type Triangle = [Grid; 3];

fn cycle([a, b, c]: Triangle) -> Triangle {
    [[a, b, c], [b, c, a], [c, a, b]].into_iter().min().unwrap()
}

struct Face {
    id: u64,
    points: [[f64; 3]; 3],
    fractions: [[f64; 2]; 3],
}

fn prepare_faces(snapshot: &Value, field: &Field<'_>) -> Result<Vec<Face>, String> {
    let [nu, nv] = field.domains.each_ref().map(|d| d.segments);
    let [cols, rows] = field
        .domains
        .each_ref()
        .map(|d| d.segments + usize::from(!d.periodic));
    let vertex_count = cols * rows;
    let mesh = &snapshot["mesh"];
    let detail_error = "mixed mesh or missing face/vertex details";
    let faces =
        array(&mesh["face_details"], field.face_count).ok_or_else(|| error(detail_error))?;
    let vertices = mesh["vertex_details"]
        .as_object()
        .filter(|v| v.len() == vertex_count)
        .ok_or_else(|| error(detail_error))?;
    for (key, count) in [
        ("faces", field.face_count),
        ("triangles", field.face_count),
        ("vertices", vertex_count),
    ] {
        require(
            mesh[key].as_u64() == Some(count as u64),
            "inconsistent mesh counts",
        )?;
    }

    let mut points = HashMap::new();
    for (key, point) in vertices {
        require(
            !key.is_empty() && key.len() <= 20 && key.bytes().all(|b| b.is_ascii_digit()),
            "invalid vertex ID key",
        )?;
        let identity = key
            .parse::<u64>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or_else(|| error("expected native u64 entity ID"))?;
        require(identity.to_string() == *key, "ambiguous vertex ID")?;
        let point = vector::<3>(point)?.map(represented_f32);
        require(
            point.iter().all(|v| v.abs() <= field.coordinate_bound),
            "represented position outside precision bounds",
        )?;
        points.insert(identity, point);
    }

    // Validate the represented UVs, then recover the authored binary64 station
    // fractions for evaluation. Wrapped stations retain seam endpoint UVs.
    let lattice = [nu, nv].map(|n| {
        (0..=n)
            .map(|i| (represented_f32(i as f64 / n as f64).to_bits(), i))
            .collect::<HashMap<_, _>>()
    });
    let mut expected = HashSet::new();
    for j in 0..nv {
        for i in 0..nu {
            let [a, b, c, d] = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]];
            for mut triangle in [[a, b, c], [a, c, d]] {
                if field.flipped {
                    triangle.swap(1, 2);
                }
                expected.insert(cycle(triangle));
            }
        }
    }

    let mut seen_faces = HashSet::new();
    let mut stations = HashMap::new();
    let mut station_ids = HashMap::new();
    let mut prepared = Vec::with_capacity(field.face_count);
    for face in faces {
        require(face.is_object(), "invalid face detail")?;
        let identity = id(&face["id"])?;
        let face_error = "invalid/duplicate native triangle";
        let ids = array(&face["vertices"], 3).ok_or_else(|| error(face_error))?;
        let uvs = array(&face["corner_uvs"], 3).ok_or_else(|| error(face_error))?;
        require(
            seen_faces.insert(identity)
                && array(&face["hole_starts"], 0).is_some()
                && face["material"].as_u64() == Some(field.material),
            face_error,
        )?;
        let ids = [id(&ids[0])?, id(&ids[1])?, id(&ids[2])?];
        require(
            ids[0] != ids[1]
                && ids[1] != ids[2]
                && ids[2] != ids[0]
                && ids.iter().all(|id| points.contains_key(id)),
            "invalid face vertex association",
        )?;
        let mut grid = [[0; 2]; 3];
        let mut fractions = [[0.; 2]; 3];
        for (corner, (&vertex, uv)) in ids.iter().zip(uvs).enumerate() {
            let uv = vector::<2>(uv)?;
            require(
                uv.iter().all(|x| (0.0..=1.0).contains(x)),
                "corner UV outside normalized domain",
            )?;
            let lattice_error = "corner UV is not native normalized lattice provenance";
            let key = uv.map(|x| {
                if x == 0. {
                    0
                } else {
                    represented_f32(x).to_bits()
                }
            });
            let ij = [
                *lattice[0]
                    .get(&key[0])
                    .ok_or_else(|| error(lattice_error))?,
                *lattice[1]
                    .get(&key[1])
                    .ok_or_else(|| error(lattice_error))?,
            ];
            grid[corner] = ij;
            fractions[corner] = [ij[0] as f64 / nu as f64, ij[1] as f64 / nv as f64];
            let station = [ij[0] % cols, ij[1] % rows];
            require(
                *stations.entry(vertex).or_insert(station) == station
                    && *station_ids.entry(station).or_insert(vertex) == vertex,
                "ambiguous vertex/UV provenance",
            )?;
        }
        require(
            expected.remove(&cycle(grid)),
            "non-native triangle/UV association",
        )?;
        prepared.push(Face {
            id: identity,
            points: ids.map(|i| points[&i]),
            fractions,
        });
    }
    require(
        stations.len() == vertex_count && expected.is_empty(),
        "incomplete native surface",
    )?;

    let outputs = snapshot["outputs"]
        .as_object()
        .ok_or_else(|| error("named native outputs required"))?;
    let point_ids = points.keys().copied().collect::<HashSet<_>>();
    for (role, kind, ids) in [
        ("faces", "face", &seen_faces),
        ("surface", "face", &seen_faces),
        ("vertices.samples", "vertex", &point_ids),
    ] {
        let name = format!("{}.{role}", field.name);
        let entities = outputs
            .get(&name)
            .filter(|selection| selection.is_object())
            .and_then(|selection| array(&selection["entities"], ids.len()))
            .ok_or_else(|| error("missing native output association"))?;
        let mut actual = HashSet::new();
        for entity in entities {
            let entity = object(entity, &["kind", "id"], "invalid native output entity")?;
            require(entity["kind"] == kind, "invalid native output entity")?;
            actual.insert(id(&entity["id"])?);
        }
        require(
            actual == *ids,
            "mixed mesh or ambiguous native output association",
        )?;
    }
    Ok(prepared)
}

fn interpolate<const N: usize>(values: &[[f64; N]; 3], weights: [f64; 3]) -> [f64; N] {
    std::array::from_fn(|axis| {
        // Sum products in corner order with a running correction, as in
        // CPython's floating-point sum. Each product retains its f64 rounding.
        let mut sum = 0.0_f64;
        let mut correction = 0.0;
        for (point, weight) in values.iter().zip(weights) {
            let term = point[axis] * weight;
            let combined = sum + term;
            correction += if sum.abs() >= term.abs() {
                (sum - combined) + term
            } else {
                (term - combined) + sum
            };
            sum = combined;
        }
        sum + correction
    })
}

/// Check the represented sampled-surface triangles and apply an optional error gate.
pub fn check_field(snapshot: &Value, max_error: Option<&Value>) -> Result<Value, String> {
    let limit = max_error.filter(|v| !v.is_null()).map(number).transpose()?;
    require(
        limit.is_none_or(|limit| limit >= 0.),
        "max_error must be nonnegative",
    )?;
    require(
        snapshot.is_object(),
        "expected an ordinary inspect snapshot",
    )?;
    require(
        snapshot["mesh"].is_object(),
        "ordinary stored program required",
    )?;
    let field = Field::parse(&snapshot["program"])?;
    let faces = prepare_faces(snapshot, &field)?;
    let mut maximum = -1.;
    let mut squared_sum = 0.0;
    let mut rms_scale = 0.0;
    let mut worst = Value::Null;
    let mut normal_min = [f64::INFINITY; 3];
    let mut normal_max = [f64::NEG_INFINITY; 3];
    for face in faces {
        let [a, b, c] = face.points;
        let ab: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let ac: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let normal = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let length = hypot(normal);
        require(
            length.is_finite() && length > 0.,
            "degenerate represented triangle",
        )?;
        for k in 0..3 {
            normal_min[k] = normal_min[k].min(normal[k] / length);
            normal_max[k] = normal_max[k].max(normal[k] / length);
        }
        for (probe, weights) in WEIGHTS.into_iter().enumerate() {
            let represented = interpolate(&face.points, weights);
            let coords = interpolate(&face.fractions, weights);
            let [u, v] = std::array::from_fn(|i| field.domains[i].at(coords[i]));
            let mut target = [0.; 3];
            for (component, expr) in target.iter_mut().zip(&field.expressions) {
                *component = expr.evaluate(u, v).map_err(|cause| {
                    if matches!(cause, crate::ModelError::Invalid(ref text) if text == "sampled_surface division by zero") {
                        error("division by zero at probe")
                    } else {
                        error("nonfinite expression at probe")
                    }
                })?;
            }
            require(
                target.iter().all(|x| x.abs() <= field.coordinate_bound),
                "field probe outside authored coordinate bound",
            )?;
            let distance = hypot(std::array::from_fn::<_, 3, _>(|i| {
                represented[i] - target[i]
            }));
            require(distance.is_finite(), "nonfinite correspondence error")?;
            if distance > rms_scale {
                let ratio = rms_scale / distance;
                squared_sum = 1. + squared_sum * (ratio * ratio);
                rms_scale = distance;
            } else if distance != 0. {
                let ratio = distance / rms_scale;
                squared_sum += ratio * ratio;
            }
            if distance > maximum {
                maximum = distance;
                worst = json!({"face": face.id, "probe": probe, "uv": coords});
            }
        }
    }
    let mut result = json!({
        "kind": "finite_sampled_field_correspondence",
        "faces": field.face_count, "probes": field.probe_count,
        "probe_policy": "triangle vertices, edge midpoints, centroid (7 uniform barycentric probes)",
        "max_error": maximum, "rms_error": rms_scale * (squared_sum / field.probe_count as f64).sqrt(),
        "worst": worst, "oriented_unit_normals": {"min": normal_min, "max": normal_max},
    });
    if let Some(limit) = limit {
        if maximum > limit {
            return Err(error(format!(
                "sampled XYZ error {maximum:.16e} exceeds max_error {limit:.16e}"
            )));
        }
        result["error_limit"] = json!(limit);
    }
    Ok(result)
}
