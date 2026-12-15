use super::{Rat, rat};
use num_traits::{Signed, Zero};
use serde::de::{Deserialize, Deserializer, Error, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_VERTICES: usize = 250_000;
const MAX_TRIANGLES: usize = 250_000;
const MAX_ATTRIBUTES: usize = 500_000;
pub(crate) const MAX_ABS_COORDINATE: f64 = 1e90;
const SAMPLE_LIMIT: usize = 8;

/// An indexed OBJ triangle surface in exported coordinates.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjMesh {
    #[serde(deserialize_with = "deserialize_positions")]
    pub positions: Vec<[f64; 3]>,
    #[serde(deserialize_with = "deserialize_triangles")]
    pub triangles: Vec<[usize; 3]>,
}

struct ExactCoordinate(f64);

impl<'de> Deserialize<'de> for ExactCoordinate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        bounded_number(&value).map(Self).ok_or_else(|| {
            D::Error::custom(
                "positions require finite, representable coordinates with abs <= 1e+90",
            )
        })
    }
}

fn deserialize_records<'de, D, T, const LIMIT: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Records<T, const LIMIT: usize>(std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Records<T, LIMIT> {
        type Value = Vec<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array of at most {LIMIT} OBJ records")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            let mut records = Vec::new();
            while let Some(record) = sequence.next_element()? {
                if records.len() == LIMIT {
                    return Err(A::Error::custom(format!(
                        "OBJ record budget exceeded ({LIMIT})"
                    )));
                }
                records.push(record);
            }
            Ok(records)
        }
    }

    deserializer.deserialize_seq(Records::<T, LIMIT>(std::marker::PhantomData))
}

fn deserialize_positions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<[f64; 3]>, D::Error> {
    let positions = deserialize_records::<D, [ExactCoordinate; 3], MAX_VERTICES>(deserializer)?;
    Ok(positions
        .into_iter()
        .map(|p| p.map(|coordinate| coordinate.0))
        .collect())
}

fn deserialize_triangles<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<[usize; 3]>, D::Error> {
    deserialize_records::<D, [usize; 3], MAX_TRIANGLES>(deserializer)
}

impl ObjMesh {
    /// Validate represented positions and zero-based indices supplied without the OBJ reader.
    pub fn validate(&self) -> Result<(), String> {
        if self.positions.len() > MAX_VERTICES {
            return Err(format!("vertex budget exceeded ({MAX_VERTICES})"));
        }
        if self.triangles.len() > MAX_TRIANGLES {
            return Err(format!("triangle budget exceeded ({MAX_TRIANGLES})"));
        }
        if self
            .positions
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > MAX_ABS_COORDINATE)
        {
            return Err("coordinates must be finite and abs <= 1e+90".into());
        }
        if self
            .triangles
            .iter()
            .flatten()
            .any(|&v| v >= self.positions.len())
        {
            return Err("triangle vertex index out of range".into());
        }
        Ok(())
    }
}

fn obj_error(path: &Path, line: usize, message: &str) -> String {
    format!("{}:{line}: {message}", path.display())
}

// Unicode decimal digit blocks accepted by Python's float parser. The index
// grammar separately requires ASCII. Each block contains the digits 0 to 9.
const DECIMAL_ZEROES: &[u32] = &[
    0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xde6,
    0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50,
    0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
    0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0, 0x11650,
    0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x16a60, 0x16b50, 0x1d7ce,
    0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e950, 0x1fbf0,
];

fn obj_number(token: &str) -> Result<f64, &'static str> {
    let numeric_error = "expected numeric coordinates";
    let normalized;
    let token = if token.is_ascii() && !token.contains('_') {
        token
    } else {
        let ascii: String = token
            .chars()
            .map(|c| {
                let c_value = u32::from(c);
                if c.is_ascii() {
                    c
                } else {
                    DECIMAL_ZEROES
                        .iter()
                        .find(|&&zero| (zero..zero + 10).contains(&c_value))
                        .map_or(c, |zero| char::from(b'0' + (c_value - zero) as u8))
                }
            })
            .collect();
        let bytes = ascii.as_bytes();
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == b'_'
                && !(i > 0
                    && bytes[i - 1].is_ascii_digit()
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
            {
                return Err(numeric_error);
            }
        }
        normalized = ascii.replace('_', "");
        &normalized
    };
    token.parse().map_err(|_| numeric_error)
}

fn obj_numbers(fields: &[&str]) -> Result<Vec<f64>, String> {
    let values = fields
        .iter()
        .map(|field| obj_number(field))
        .collect::<Result<Vec<_>, _>>()?;
    if values
        .iter()
        .any(|v| !v.is_finite() || v.abs() > MAX_ABS_COORDINATE)
    {
        return Err("coordinates must be finite and abs <= 1e+90".into());
    }
    Ok(values)
}

fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut result = String::new();
    result.push(quote);
    for ch in text.chars() {
        if ch == quote || ch == '\\' {
            result.push('\\');
        }
        if ch.is_control() {
            result.extend(ch.escape_debug());
        } else {
            result.push(ch);
        }
    }
    result.push(quote);
    result
}

fn token_repr(text: &str) -> String {
    repr(&text.chars().take(40).collect::<String>())
}

fn obj_index(token: &str, count: usize, kind: &str) -> Result<usize, String> {
    let digits = token.strip_prefix(['+', '-']).unwrap_or(token);
    if digits.is_empty() || token.len() > 12 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return Err(format!("invalid {kind} index {}", token_repr(token)));
    }
    let value = token.parse::<i64>().expect("bounded decimal token");
    let resolved = if value > 0 {
        value - 1
    } else {
        count as i64 + value
    };
    if value == 0 || !(0..count as i64).contains(&resolved) {
        return Err(format!(
            "{kind} index {} out of range for {count} preceding records",
            repr(token)
        ));
    }
    Ok(resolved as usize)
}

fn parse_record(
    fields: &[&str],
    mesh: &mut ObjMesh,
    vt: &mut usize,
    vn: &mut usize,
) -> Result<(), String> {
    let Some((&kind, values)) = fields.split_first() else {
        return Ok(());
    };
    match kind {
        "v" => {
            if !matches!(values.len(), 3 | 4) {
                return Err("v requires XYZ and optional homogeneous weight 1".into());
            }
            let xyz = obj_numbers(values)?;
            if xyz.len() == 4 && xyz[3] != 1.0 {
                return Err("world-coordinate audit requires homogeneous vertex weight 1".into());
            }
            mesh.positions.push([xyz[0], xyz[1], xyz[2]]);
            if mesh.positions.len() > MAX_VERTICES {
                return Err(format!("vertex budget exceeded ({MAX_VERTICES})"));
            }
        }
        "vt" | "vn" => {
            if (kind == "vt" && !(1..=3).contains(&values.len()))
                || (kind == "vn" && values.len() != 3)
            {
                return Err(format!("invalid {kind} coordinate count"));
            }
            obj_numbers(values)?;
            if kind == "vt" {
                *vt += 1;
            } else {
                *vn += 1;
            }
            if *vt + *vn > MAX_ATTRIBUTES {
                return Err(format!(
                    "UV/normal record budget exceeded ({MAX_ATTRIBUTES})"
                ));
            }
        }
        "f" => {
            if values.len() != 3 {
                return Err(
                    "audit requires already triangulated f records (exactly three corners)".into(),
                );
            }
            let mut triangle = [0; 3];
            for (index, corner) in values.iter().enumerate() {
                let mut parts = corner.split('/');
                let vertex = parts.next().unwrap_or("");
                let texture = parts.next();
                let normal = parts.next();
                if vertex.is_empty() || parts.next().is_some() {
                    return Err(format!("invalid face corner {}", token_repr(corner)));
                }
                triangle[index] = obj_index(vertex, mesh.positions.len(), "vertex")?;
                if let Some(texture) = texture.filter(|part| !part.is_empty()) {
                    obj_index(texture, *vt, "texture")?;
                }
                if let Some(normal) = normal.filter(|part| !part.is_empty()) {
                    obj_index(normal, *vn, "normal")?;
                }
                if normal == Some("") || (normal.is_none() && texture == Some("")) {
                    return Err(format!("incomplete face corner {}", token_repr(corner)));
                }
            }
            mesh.triangles.push(triangle);
            if mesh.triangles.len() > MAX_TRIANGLES {
                return Err(format!("triangle budget exceeded ({MAX_TRIANGLES})"));
            }
        }
        "o" | "g" | "s" | "mtllib" | "usemtl" => {}
        _ => {
            return Err(format!(
                "unsupported OBJ record {}; only triangle surfaces are audited",
                token_repr(kind)
            ));
        }
    }
    Ok(())
}

/// Read a bounded UTF-8 triangle OBJ. Indices refer to records preceding each face.
pub fn read_obj(path: &Path) -> Result<ObjMesh, String> {
    let io_error = |error: std::io::Error| format!("{}: {error}", path.display());
    let mut stream = BufReader::new(File::open(path).map_err(io_error)?);
    let mut raw = Vec::new();
    let mut mesh = ObjMesh::default();
    let (mut line, mut total_bytes, mut vt, mut vn) = (0, 0, 0, 0);
    loop {
        raw.clear();
        let count = (&mut stream)
            .take((MAX_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut raw)
            .map_err(io_error)?;
        if count == 0 {
            break;
        }
        line += 1;
        total_bytes += count;
        if count > MAX_LINE_BYTES {
            return Err(obj_error(
                path,
                line,
                &format!("line exceeds {MAX_LINE_BYTES} bytes"),
            ));
        }
        if total_bytes > MAX_BYTES {
            return Err(obj_error(
                path,
                line,
                &format!("file exceeds {MAX_BYTES} bytes"),
            ));
        }
        let text =
            std::str::from_utf8(&raw).map_err(|_| obj_error(path, line, "expected UTF-8 text"))?;
        let body = text.split_once('#').map_or(text, |(body, _)| body);
        let fields: Vec<_> = body
            .split(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
            .filter(|field| !field.is_empty())
            .collect();
        parse_record(&fields, &mut mesh, &mut vt, &mut vn)
            .map_err(|error| obj_error(path, line, &error))?;
    }
    Ok(mesh)
}

/// Accurate sum of finite terms using non-overlapping partials and a final
/// round-to-nearest adjustment when the first discarded partial is half an ULP.
pub(crate) fn fsum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut partials: Vec<f64> = Vec::new();
    for mut x in values {
        let mut kept = 0;
        for i in 0..partials.len() {
            let mut y = partials[i];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                partials[kept] = lo;
                kept += 1;
            }
            x = hi;
        }
        partials.truncate(kept);
        if x != 0.0 {
            partials.push(x);
        }
    }
    let mut hi = partials.pop().unwrap_or(0.0);
    while let Some(x) = partials.pop() {
        let previous = hi;
        hi = previous + x;
        let lo = x - (hi - previous);
        if lo != 0.0 {
            if partials
                .last()
                .is_some_and(|y| (*y > 0.0 && lo > 0.0) || (*y < 0.0 && lo < 0.0))
            {
                let doubled = lo * 2.0;
                let adjusted = hi + doubled;
                if adjusted - hi == doubled {
                    hi = adjusted;
                }
            }
            break;
        }
    }
    hi
}

/// Scaled Euclidean norm, retaining the product residuals and the first-order
/// square-root correction. Scaling by a power of two preserves ordinary inputs.
pub(crate) fn hypot<const N: usize>(values: [f64; N]) -> f64 {
    let max = values.iter().fold(0.0_f64, |max, v| max.max(v.abs()));
    if max == 0.0 || !max.is_finite() {
        return max;
    }
    let exponent = ((max.to_bits() >> 52) & 0x7ff) as i32 - 1023;
    let scale = if exponent == 1023 {
        f64::from_bits(1 << 51)
    } else {
        f64::from_bits(((1023 - exponent.max(-1022)) as u64) << 52)
    };
    let scaled = values.map(|v| v * scale);
    let norm = fsum(scaled.iter().map(|v| v * v)).sqrt();
    let residual = fsum(
        scaled
            .iter()
            .flat_map(|v| {
                let product = v * v;
                [product, v.mul_add(*v, -product)]
            })
            .chain([-norm * norm, (-norm).mul_add(norm, norm * norm)]),
    );
    (norm + residual / (2.0 * norm)) / scale
}

fn exact_number(value: &Value) -> Option<Rat> {
    let number = value.as_number()?;
    if let Some(integer) = number.as_i64() {
        return Some(Rat::from_integer(integer.into()));
    }
    if let Some(integer) = number.as_u64() {
        return Some(Rat::from_integer(integer.into()));
    }
    Some(rat(number.as_f64()?))
}

pub(crate) fn bounded_number(value: &Value) -> Option<f64> {
    let number = value.as_number()?;
    let float = number.as_f64()?;
    if !float.is_finite() || float.abs() > MAX_ABS_COORDINATE {
        return None;
    }
    let integer = number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from));
    // The i128 cast covers even the rounded f64 immediately above u64::MAX.
    integer
        .is_none_or(|original| original == float as i128)
        .then_some(float)
}

fn python_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| python_equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| python_equal(a, b)))
        }
        (Value::Number(_), Value::Number(_)) => exact_number(a) == exact_number(b),
        (Value::Bool(a), Value::Number(_)) => {
            exact_number(b) == Some(Rat::from_integer(u8::from(*a).into()))
        }
        (Value::Number(_), Value::Bool(b)) => {
            exact_number(a) == Some(Rat::from_integer(u8::from(*b).into()))
        }
        _ => a == b,
    }
}

fn expected_mismatches(
    report: &Value,
    expected: &Value,
    prefix: &str,
    result: &mut Vec<Value>,
) -> Result<(), String> {
    let expected = expected
        .as_object()
        .ok_or("expected must be a nested dictionary of exact report values")?;
    let report = report.as_object().expect("report is an object");
    for key in expected.keys() {
        if !report.contains_key(key) || matches!(key.as_str(), "expected_mismatches" | "ok") {
            return Err(format!(
                "unknown or unsupported expected field {}",
                repr(&format!("{prefix}{key}"))
            ));
        }
    }
    for (key, wanted) in expected {
        let actual = &report[key];
        let name = format!("{prefix}{key}");
        if wanted.is_object() {
            if !actual.is_object() {
                return Err(format!("expected field {} is not an object", repr(&name)));
            }
            expected_mismatches(actual, wanted, &format!("{name}."), result)?;
        } else if !python_equal(actual, wanted) {
            result.push(json!({"field": name, "expected": wanted, "actual": actual}));
        }
    }
    Ok(())
}

fn components(
    nodes: impl IntoIterator<Item = usize>,
    adjacency: &HashMap<usize, Vec<usize>>,
) -> Vec<Vec<usize>> {
    let mut seeds: Vec<_> = nodes.into_iter().collect();
    seeds.sort_unstable();
    let mut remaining: HashSet<_> = seeds.iter().copied().collect();
    let mut result = Vec::new();
    for seed in seeds {
        if !remaining.remove(&seed) {
            continue;
        }
        let mut component = Vec::new();
        let mut pending = vec![seed];
        while let Some(current) = pending.pop() {
            component.push(current);
            if let Some(neighbors) = adjacency.get(&current) {
                pending.extend(
                    neighbors
                        .iter()
                        .copied()
                        .filter(|neighbor| remaining.remove(neighbor)),
                );
            }
        }
        result.push(component);
    }
    result
}

fn position_key(point: [f64; 3]) -> [u64; 3] {
    point.map(|x| if x == 0.0 { 0 } else { x.to_bits() })
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn signed_volume(mesh: &ObjMesh, components: &[Vec<usize>]) -> f64 {
    fsum(components.iter().map(|component| {
        let first = *component.iter().min().expect("nonempty component");
        let origin = mesh.positions[mesh.triangles[first][0]];
        fsum(component.iter().map(|&face| {
            let [p, q, r] = mesh.triangles[face].map(|vertex| sub(mesh.positions[vertex], origin));
            let qr = cross(q, r);
            (p[0] * qr[0] + p[1] * qr[1] + p[2] * qr[2]) / 6.0
        }))
    }))
}

/// Audit topology and floating-point diagnostics of an OBJ parsed by [read_obj].
pub fn check_obj(mesh: &ObjMesh, expected: Option<&Value>) -> Result<Value, String> {
    mesh.validate()?;
    let ObjMesh {
        positions,
        triangles,
    } = mesh;
    let mut edges: BTreeMap<[usize; 2], Vec<(usize, usize, usize)>> = BTreeMap::new();
    let mut incident: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut triangle_keys = HashSet::new();
    let mut geometry_keys = HashSet::new();
    let mut duplicate_triangles = Vec::new();
    let mut geometric_duplicates = Vec::new();
    let mut zero_area = Vec::new();
    let mut areas = Vec::with_capacity(triangles.len());
    for (face, &[a, b, c]) in triangles.iter().enumerate() {
        let mut key = [a, b, c];
        key.sort_unstable();
        for (i, &vertex) in key.iter().enumerate() {
            if i == 0 || vertex != key[i - 1] {
                incident.entry(vertex).or_default().push(face);
            }
        }
        for (start, end) in [(a, b), (b, c), (c, a)] {
            edges
                .entry([start.min(end), start.max(end)])
                .or_default()
                .push((face, start, end));
        }
        if !triangle_keys.insert(key) {
            duplicate_triangles.push(face + 1);
        }
        let [p, q, r] = [positions[a], positions[b], positions[c]];
        let mut geometry_key = [p, q, r].map(position_key);
        geometry_key.sort_unstable();
        if !geometry_keys.insert(geometry_key) {
            geometric_duplicates.push(face + 1);
        }
        let area = hypot(cross(sub(q, p), sub(r, p))) / 2.0;
        areas.push(area);
        if area == 0.0 {
            zero_area.push(face + 1);
        }
    }

    let mut adjacency: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut boundary: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut nonmanifold_edges = Vec::new();
    let mut winding = Vec::new();
    let mut boundary_edge_count = 0;
    for (&[a, b], uses) in &edges {
        if uses.len() > 2 || a == b {
            nonmanifold_edges.push([a + 1, b + 1]);
        }
        if let [(_, from_a, to_a), (_, from_b, to_b)] = uses.as_slice()
            && (from_a, to_a) == (from_b, to_b)
        {
            winding.push([a + 1, b + 1]);
        }
        if uses.len() == 1 {
            boundary_edge_count += 1;
            boundary.entry(a).or_default().push(b);
            if a != b {
                boundary.entry(b).or_default().push(a);
            }
        }
        let first = uses[0].0;
        for &(face, _, _) in &uses[1..] {
            if face != first {
                adjacency.entry(first).or_default().push(face);
                adjacency.entry(face).or_default().push(first);
            }
        }
    }

    let mut nonmanifold_vertices = Vec::new();
    for (&vertex, faces) in &incident {
        let mut link: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut malformed = false;
        for &face in faces {
            let mut others = triangles[face].into_iter().filter(|&other| other != vertex);
            match (others.next(), others.next()) {
                (Some(a), Some(b)) if a != b => {
                    link.entry(a).or_default().push(b);
                    link.entry(b).or_default().push(a);
                }
                _ => malformed = true,
            }
        }
        let boundary_degree = boundary.get(&vertex).map_or(0, Vec::len);
        let connected = components(link.keys().copied(), &link).len() == 1;
        let cycle = boundary_degree == 0
            && !link.is_empty()
            && link.values().all(|neighbors| neighbors.len() == 2);
        let chain = boundary_degree == 2
            && link
                .values()
                .filter(|neighbors| neighbors.len() == 1)
                .count()
                == 2
            && link
                .values()
                .all(|neighbors| matches!(neighbors.len(), 1 | 2));
        if malformed || !connected || !(cycle || chain) {
            nonmanifold_vertices.push(vertex + 1);
        }
    }
    nonmanifold_vertices.sort_unstable();
    let components_by_face = components(0..triangles.len(), &adjacency);
    let boundary_components = components(boundary.keys().copied(), &boundary);
    let boundary_loops = boundary_components
        .iter()
        .filter(|component| component.iter().all(|v| boundary[v].len() == 2))
        .count();
    let unique_positions: HashSet<_> = positions.iter().copied().map(position_key).collect();
    let orphan_vertices: Vec<_> = (0..positions.len())
        .filter(|v| !incident.contains_key(v))
        .map(|v| v + 1)
        .collect();
    let edge_manifold = nonmanifold_edges.is_empty();
    let vertex_manifold = nonmanifold_vertices.is_empty();
    let oriented = winding.is_empty() && edge_manifold;
    let closed = !triangles.is_empty() && boundary.is_empty() && edge_manifold && vertex_manifold;
    let signed_volume =
        (closed && oriented && zero_area.is_empty() && geometric_duplicates.is_empty())
            .then(|| signed_volume(mesh, &components_by_face));
    let counts = json!({
        "vertices": positions.len(), "used_vertices": incident.len(),
        "edges": edges.len(), "triangles": triangles.len(), "components": components_by_face.len(),
        "boundary_edges": boundary_edge_count, "boundary_loops": boundary_loops,
        "boundary_nonloop_components": boundary_components.len() - boundary_loops,
        "orphan_vertices": orphan_vertices.len(), "zero_area_triangles": zero_area.len(),
        "duplicate_triangles": duplicate_triangles.len(), "geometric_duplicate_triangles": geometric_duplicates.len(),
        "duplicate_position_vertices": positions.len() - unique_positions.len(),
        "nonmanifold_edges": nonmanifold_edges.len(), "nonmanifold_vertices": nonmanifold_vertices.len(),
        "winding_conflicts": winding.len(),
    });
    fn issue<T: serde::Serialize>(code: &str, witnesses: &[T]) -> Option<Value> {
        (!witnesses.is_empty()).then(|| json!({
            "code": code, "count": witnesses.len(), "samples": &witnesses[..witnesses.len().min(SAMPLE_LIMIT)],
        }))
    }
    let mut issues: Vec<_> = [
        issue("nonmanifold_edges", &nonmanifold_edges),
        issue("nonmanifold_vertices", &nonmanifold_vertices),
        issue("winding_conflicts", &winding),
        issue("zero_area_triangles", &zero_area),
        issue("duplicate_triangles", &duplicate_triangles),
        issue("geometric_duplicate_triangles", &geometric_duplicates),
        issue("orphan_vertices", &orphan_vertices),
    ]
    .into_iter()
    .flatten()
    .collect();
    if triangles.is_empty() {
        issues.push(json!({"code": "empty_surface", "count": 1, "samples": []}));
    }

    let bounds = positions.first().map(|first| {
        let mut lo = *first;
        let mut hi = *first;
        for p in &positions[1..] {
            for i in 0..3 {
                if p[i] < lo[i] {
                    lo[i] = p[i];
                }
                if p[i] > hi[i] {
                    hi[i] = p[i];
                }
            }
        }
        json!({"min": lo, "max": hi})
    });
    let area = areas.first().map(|_| {
        json!({
            "total": fsum(areas.iter().copied()),
            "min": areas.iter().copied().fold(f64::INFINITY, f64::min),
            "max": areas.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        })
    });
    let max_abs = positions.iter().flatten().map(|v| v.abs()).reduce(f64::max);
    let mut report = json!({
        "ok": issues.is_empty(),
        "counts": counts,
        "topology": {
            "edge_manifold": edge_manifold, "vertex_manifold": vertex_manifold,
            "consistently_oriented": oriented, "closed": closed,
            "euler_characteristic": incident.len() as i64 - edges.len() as i64 + triangles.len() as i64,
        },
        "bounds": bounds, "area": area, "max_abs_coordinate": max_abs,
        "signed_volume": signed_volume, "self_intersections": "not_checked",
        "issues": issues, "expected_mismatches": [],
    });
    if let Some(expected) = expected.filter(|value| !value.is_null()) {
        let mut mismatches = Vec::new();
        expected_mismatches(&report, expected, "", &mut mismatches)?;
        report["ok"] = json!(issues.is_empty() && mismatches.is_empty());
        report["expected_mismatches"] = json!(mismatches);
    }
    Ok(report)
}

/// Require positive exact net signed volume after validating closed topology.
pub fn require_positive_volume(mesh: &ObjMesh) -> Result<(), String> {
    mesh.validate()?;
    fn bounded(value: Rat) -> Result<Rat, String> {
        if value.numer().bits().max(value.denom().bits()) > 16384 {
            return Err("exact arithmetic numerator/denominator budget exceeded".into());
        }
        Ok(value)
    }
    let Some(first) = mesh.triangles.first() else {
        return Err("material queries require positive exact net signed volume".into());
    };
    let origin = mesh.positions[first[0]].map(rat);
    let mut relative = HashMap::new();
    let mut volume6 = Rat::zero();
    for triangle in &mesh.triangles {
        for &vertex in triangle {
            if let std::collections::hash_map::Entry::Vacant(entry) = relative.entry(vertex) {
                let [x, y, z] = mesh.positions[vertex].map(rat);
                entry.insert([
                    bounded(x - &origin[0])?,
                    bounded(y - &origin[1])?,
                    bounded(z - &origin[2])?,
                ]);
            }
        }
        let [p, q, r] = triangle.map(|vertex| &relative[&vertex]);
        let determinant = bounded(
            &p[0] * (&q[1] * &r[2] - &q[2] * &r[1])
                + &p[1] * (&q[2] * &r[0] - &q[0] * &r[2])
                + &p[2] * (&q[0] * &r[1] - &q[1] * &r[0]),
        )?;
        volume6 = bounded(volume6 + determinant)?;
    }
    if !volume6.is_positive() {
        return Err("material queries require positive exact net signed volume".into());
    }
    Ok(())
}

struct LandmarkOptions<'a> {
    landmarks: Vec<[f64; 3]>,
    tolerance: f64,
    authored_tolerance: &'a Value,
    cover_all: bool,
}

fn landmark_options(options: &Value) -> Result<LandmarkOptions<'_>, String> {
    let options = options
        .as_object()
        .filter(|options| {
            options.contains_key("points")
                && options.contains_key("tolerance")
                && options
                    .keys()
                    .all(|key| matches!(key.as_str(), "points" | "tolerance" | "cover_all"))
        })
        .ok_or("Landmarks require points and tolerance; cover_all is optional")?;
    let tolerance_error = "Require finite nonnegative tolerance and boolean cover_all";
    let tolerance = bounded_number(&options["tolerance"])
        .filter(|n| *n >= 0.0)
        .ok_or(tolerance_error)?;
    let cover_all = match options.get("cover_all") {
        Some(value) => value.as_bool().ok_or(tolerance_error)?,
        None => false,
    };
    let points = options["points"]
        .as_array()
        .filter(|points| (1..=4096).contains(&points.len()))
        .ok_or("Provide 1 to 4096 XYZ landmarks")?;
    let mut landmarks = Vec::with_capacity(points.len());
    let point_error = "Each landmark requires three finite, representable coordinates";
    for point in points {
        let point = point
            .as_array()
            .filter(|point| point.len() == 3)
            .ok_or(point_error)?;
        landmarks.push([
            bounded_number(&point[0]).ok_or(point_error)?,
            bounded_number(&point[1]).ok_or(point_error)?,
            bounded_number(&point[2]).ok_or(point_error)?,
        ]);
    }
    Ok(LandmarkOptions {
        landmarks,
        tolerance,
        authored_tolerance: &options["tolerance"],
        cover_all,
    })
}

/// Measure bidirectional nearest distances between landmarks and used OBJ vertices.
pub fn check_landmarks(mesh: &ObjMesh, options: &Value) -> Result<Value, String> {
    check_normalized_landmarks(mesh, landmark_options(options)?)
}

/// Validate the landmark request before reading the OBJ.
pub fn check_landmarks_path(path: &Path, options: &Value) -> Result<Value, String> {
    let options = landmark_options(options)?;
    check_normalized_landmarks(&read_obj(path)?, options)
}

fn check_normalized_landmarks(
    mesh: &ObjMesh,
    options: LandmarkOptions<'_>,
) -> Result<Value, String> {
    mesh.validate()?;
    let LandmarkOptions {
        landmarks,
        tolerance,
        authored_tolerance,
        cover_all,
    } = options;
    let mut used: Vec<_> = mesh
        .triangles
        .iter()
        .flatten()
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    used.sort_unstable();
    if used.is_empty() {
        return Err("Landmark check requires at least one exported triangle".into());
    }
    if used.len() * landmarks.len() > 8_000_000 {
        return Err("Landmark check exceeds eight million vertex/landmark pairs".into());
    }
    let mut nearest = vec![f64::INFINITY; landmarks.len()];
    let mut worst_vertex = 0;
    let mut worst_distance = -1.0;
    for &index in &used {
        let mut vertex_min = f64::INFINITY;
        for (i, &point) in landmarks.iter().enumerate() {
            let distance = hypot(sub(mesh.positions[index], point));
            nearest[i] = nearest[i].min(distance);
            vertex_min = vertex_min.min(distance);
        }
        if vertex_min > worst_distance {
            worst_vertex = index;
            worst_distance = vertex_min;
        }
    }
    let worst_landmark = (1..nearest.len()).fold(0, |worst, i| {
        if nearest[i] > nearest[worst] {
            i
        } else {
            worst
        }
    });
    Ok(json!({
        "ok": nearest[worst_landmark] <= tolerance && (!cover_all || worst_distance <= tolerance),
        "tolerance": authored_tolerance,
        "landmarks": landmarks.len(), "used_vertices": used.len(),
        "landmark_to_vertex_max": nearest[worst_landmark], "landmark_index": worst_landmark,
        "cover_all": cover_all, "vertex_to_landmark_max": worst_distance, "obj_vertex_number": worst_vertex + 1,
    }))
}
