mod fidelity;
pub use fidelity::{
    GlbFidelityMismatches, GlbFidelityReport, GlbFidelityWitness, check_owned_glb_fidelity,
    check_owned_glb_fidelity_with_textures,
};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

use num_bigint::BigInt;
use num_traits::Zero;
use serde_json::{Value, json};

use super::panels::edges;
use super::{fsum, hypot, json_input};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_JSON: usize = 4 * 1024 * 1024;
const MAX_RECORDS: usize = 4096;
const MAX_INSTANCES: usize = 1024;
const MAX_DECODED: usize = 250_000;
const MAX_DRAWN: usize = 500_000;
const MAX_COORDINATE: f64 = 1e30;
const MAX_COMPONENT_VOLUMES: usize = 64;

type Point = [f64; 3];
type Triangle = [Point; 3];
type Matrix = [[f64; 4]; 4];
const IDENTITY: Matrix = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

fn need(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn integer(value: &Value, maximum: usize, label: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|&value| value <= maximum)
        .ok_or_else(|| format!("invalid {label}"))
}

fn index<T>(items: &[T], value: &Value, label: &str) -> Result<usize, String> {
    let index = integer(value, items.len(), label)?;
    need(index < items.len(), &format!("invalid {label}"))?;
    Ok(index)
}

fn reference<'a, T>(items: &'a [T], value: &Value, label: &str) -> Result<&'a T, String> {
    Ok(&items[index(items, value, label)?])
}

fn coordinates(values: impl IntoIterator<Item = f64>) -> bool {
    values
        .into_iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
}

fn vector(value: &Value, length: usize, label: &str) -> Result<Vec<f64>, String> {
    value
        .as_array()
        .filter(|values| values.len() == length)
        .ok_or_else(|| format!("invalid {label}"))?
        .iter()
        .map(|value| {
            value
                .as_f64()
                .filter(|v| coordinates([*v]))
                .ok_or_else(|| format!("nonfinite or excessive {label}"))
        })
        .collect()
}

fn vector_or<const N: usize>(
    value: Option<&Value>,
    default: [f64; N],
    label: &str,
) -> Result<[f64; N], String> {
    value
        .map(|value| vector(value, N, label).map(|v| v.try_into().unwrap()))
        .transpose()
        .map(|v| v.unwrap_or(default))
}

fn multiply(a: Matrix, b: Matrix) -> Result<Matrix, String> {
    let product: Matrix =
        std::array::from_fn(|i| std::array::from_fn(|j| fsum((0..4).map(|k| a[i][k] * b[k][j]))));
    need(
        coordinates(product.into_iter().flatten()),
        "world transform overflow",
    )?;
    Ok(product)
}

fn cross(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}

fn triple(a: Point, b: Point, c: Point) -> f64 {
    let cross = cross(b, c);
    // Match the compensated corner-order sum used for Python float terms.
    let mut sum = 0.0_f64;
    let mut correction = 0.0;
    for i in 0..3 {
        let term = a[i] * cross[i];
        let combined = sum + term;
        correction += if sum.abs() >= term.abs() {
            (sum - combined) + term
        } else {
            (term - combined) + sum
        };
        sum = combined;
    }
    sum + correction
}

fn determinant(matrix: Matrix) -> f64 {
    let [a, b, c, _] = matrix.map(|[x, y, z, _]| [x, y, z]);
    triple(a, b, c)
}

fn integer_determinant(matrix: &Value, exact: Option<&Value>) -> Option<BigInt> {
    let mut values = Vec::with_capacity(9);
    for col in 0..3 {
        for row in 0..3 {
            let i = 4 * col + row;
            let value = &matrix[i];
            let integer = if let Some(value) = value.as_i64() {
                BigInt::from(value)
            } else if let Some(value) = value.as_u64() {
                BigInt::from(value)
            } else if value.is_number() {
                exact?[i].as_str()?.parse().ok()?
            } else {
                return None;
            };
            values.push(integer);
        }
    }
    let at = |row: usize, col: usize| &values[3 * col + row];
    Some(
        (0..3)
            .map(|j| {
                at(0, j)
                    * (at(1, (j + 1) % 3) * at(2, (j + 2) % 3)
                        - at(1, (j + 2) % 3) * at(2, (j + 1) % 3))
            })
            .sum(),
    )
}

fn matrix(node: &Value, exact_node: Option<&Value>) -> Result<Matrix, String> {
    let matrix = if let Some(value) = node.get("matrix") {
        need(
            ["translation", "rotation", "scale"]
                .iter()
                .all(|key| node.get(key).is_none()),
            "matrix and TRS cannot coexist",
        )?;
        let v = vector(value, 16, "matrix")?;
        let m: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| v[4 * j + i]));
        need(m[3] == IDENTITY[3], "matrix must be affine")?;
        if let Some(exact_det) =
            integer_determinant(value, exact_node.and_then(|n| n.get("matrix")))
        {
            need(!exact_det.is_zero(), "singular or excessive transform")?;
            return Ok(m);
        }
        m
    } else {
        let t = vector_or(node.get("translation"), [0.; 3], "translation")?;
        let s = vector_or(node.get("scale"), [1.; 3], "scale")?;
        let [x, y, z, w] = vector_or(node.get("rotation"), [0., 0., 0., 1.], "rotation")?;
        need(
            (hypot([x, y, z, w]) - 1.0).abs() <= 1e-6,
            "rotation must be unit quaternion",
        )?;
        let r = [
            [
                1. - 2. * (y * y + z * z),
                2. * (x * y - z * w),
                2. * (x * z + y * w),
            ],
            [
                2. * (x * y + z * w),
                1. - 2. * (x * x + z * z),
                2. * (y * z - x * w),
            ],
            [
                2. * (x * z - y * w),
                2. * (y * z + x * w),
                1. - 2. * (x * x + y * y),
            ],
        ];
        let [a, b, c] =
            std::array::from_fn(|i| [r[i][0] * s[0], r[i][1] * s[1], r[i][2] * s[2], t[i]]);
        [a, b, c, IDENTITY[3]]
    };
    let det = determinant(matrix);
    need(
        det.is_finite() && det != 0.0,
        "singular or excessive transform",
    )?;
    Ok(matrix)
}

fn world_point(world: Matrix, point: Point) -> Result<Point, String> {
    let [x, y, z] =
        std::array::from_fn(|i| fsum((0..3).map(|j| world[i][j] * point[j])) + world[i][3]);
    need(coordinates([x, y, z]), "world position overflow")?;
    Ok([x, -z, y])
}

fn bounds(points: impl IntoIterator<Item = Point>) -> Option<[Point; 2]> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let (mut min, mut max) = (first, first);
    for point in points {
        for i in 0..3 {
            min[i] = min[i].min(point[i]);
            max[i] = max[i].max(point[i]);
        }
    }
    Some([min, max])
}

fn report_bounds(bounds: Option<[Point; 2]>) -> Value {
    bounds.map_or(Value::Null, |[min, max]| json!({"min":min,"max":max}))
}

fn difference(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn point_key(point: Point) -> [u64; 3] {
    point.map(|v| if v == 0. { 0 } else { v.to_bits() })
}

#[derive(Default)]
struct EdgeUse {
    faces: Vec<usize>,
    forward: usize,
}

fn topology(triangles: &[Triangle]) -> Value {
    // Equal represented positions are identified across primitive seams.
    let mut ids = HashMap::new();
    let mut edge_uses = HashMap::<(usize, usize), EdgeUse>::new();
    let mut links = Vec::<Vec<(usize, usize)>>::new();
    let mut seen = HashSet::new();
    let (mut duplicate, mut degenerate) = (0, 0);
    for (face, &points) in triangles.iter().enumerate() {
        let t = points.map(|p| {
            let next = ids.len();
            *ids.entry(point_key(p)).or_insert_with(|| {
                links.push(Vec::new());
                next
            })
        });
        let mut key = t;
        key.sort_unstable();
        duplicate += usize::from(!seen.insert(key));
        let [a, b, c] = points;
        degenerate += usize::from(cross(difference(b, a), difference(c, a)) == [0.; 3]);
        for (&a, &b) in edges(&t) {
            let uses = edge_uses.entry((a.min(b), a.max(b))).or_default();
            uses.faces.push(face);
            uses.forward += usize::from(a <= b);
        }
        for (i, &v) in t.iter().enumerate() {
            links[v].push((t[(i + 1) % 3], t[(i + 2) % 3]));
        }
    }
    let mut boundary_degree = vec![0; ids.len()];
    let mut adjacency = vec![Vec::new(); triangles.len()];
    let (mut boundary_edges, mut nonmanifold_edges, mut winding_conflicts) = (0, 0, 0);
    for (&(a, b), uses) in &edge_uses {
        let degree = uses.faces.len();
        if degree == 1 {
            boundary_edges += 1;
            boundary_degree[a] += 1;
            boundary_degree[b] += 1;
        }
        nonmanifold_edges += usize::from(degree > 2 || a == b);
        winding_conflicts += usize::from(degree == 2 && uses.forward != 1);
        let first = uses.faces[0];
        for &other in &uses.faces[1..] {
            adjacency[first].push(other);
            adjacency[other].push(first);
        }
    }
    let nonmanifold_vertices = links
        .iter()
        .zip(boundary_degree)
        .filter(|(pairs, boundary)| {
            let mut adjacent = HashMap::<usize, Vec<usize>>::new();
            for &(a, b) in pairs.iter() {
                adjacent.entry(a).or_default().push(b);
                adjacent.entry(b).or_default().push(a);
            }
            let mut visited = HashSet::new();
            let mut pending = vec![*adjacent.keys().next().unwrap()];
            while let Some(vertex) = pending.pop() {
                if visited.insert(vertex) {
                    pending.extend(&adjacent[&vertex]);
                }
            }
            let good_degree = match boundary {
                0 => adjacent.values().all(|v| v.len() == 2),
                2 => {
                    adjacent.values().all(|v| matches!(v.len(), 1 | 2))
                        && adjacent.values().filter(|v| v.len() == 1).count() == 2
                }
                _ => false,
            };
            visited.len() != adjacent.len() || !good_degree || pairs.iter().any(|&(a, b)| a == b)
        })
        .count();
    let closed = !triangles.is_empty()
        && boundary_edges == 0
        && nonmanifold_edges == 0
        && nonmanifold_vertices == 0;
    let oriented = winding_conflicts == 0 && nonmanifold_edges == 0;
    let mut visited = vec![false; triangles.len()];
    let mut components = 0;
    let mut volumes = (closed && oriented && degenerate == 0 && duplicate == 0).then(Vec::new);
    for seed in 0..triangles.len() {
        if visited[seed] {
            continue;
        }
        components += 1;
        visited[seed] = true;
        let origin = triangles[seed][0];
        let mut pending = vec![seed];
        let mut terms = Vec::new();
        while let Some(face) = pending.pop() {
            if volumes.is_some() {
                let [a, b, c] = triangles[face].map(|p| difference(p, origin));
                terms.push(triple(a, b, c) / 6.0);
            }
            for &other in &adjacency[face] {
                if !visited[other] {
                    visited[other] = true;
                    pending.push(other);
                }
            }
        }
        if let Some(volumes) = &mut volumes {
            volumes.push(fsum(terms));
        }
    }
    let minimum = volumes
        .as_ref()
        .and_then(|v| v.iter().copied().reduce(f64::min));
    json!({
        "position_vertices":ids.len(),"triangles":triangles.len(),"boundary_edges":boundary_edges,
        "nonmanifold_edges":nonmanifold_edges,"nonmanifold_vertices":nonmanifold_vertices,
        "winding_conflicts":winding_conflicts,"degenerate_triangles":degenerate,"duplicate_triangles":duplicate,
        "closed":closed,"consistently_oriented":oriented,"components":components,
        "component_signed_volumes":volumes.as_ref().map(|v| &v[..v.len().min(MAX_COMPONENT_VOLUMES)]),
        "minimum_component_signed_volume":minimum,
        "component_volumes_truncated":volumes.as_ref().is_some_and(|v| v.len() > MAX_COMPONENT_VOLUMES),
        "signed_volume":volumes.map(fsum),"closed_outward":minimum.is_some_and(|v| v > 0.0)
    })
}

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn chunks(data: &[u8]) -> Result<(&[u8], &[u8]), String> {
    need(
        (20..=MAX_BYTES).contains(&data.len()),
        "GLB byte budget/header",
    )?;
    need(
        word(data, 0) == 0x46546c67 && word(data, 4) == 2 && word(data, 8) as usize == data.len(),
        "invalid GLB header",
    )?;
    let mut offset = 12;
    let mut chunks = Vec::new();
    while offset < data.len() {
        need(data.len() - offset >= 8, "truncated chunk header")?;
        let size = word(data, offset) as usize;
        let kind = word(data, offset + 4);
        offset += 8;
        need(
            size.is_multiple_of(4) && size <= data.len() - offset,
            "invalid chunk bounds",
        )?;
        chunks.push((kind, &data[offset..offset + size]));
        offset += size;
        need(chunks.len() <= 2, "unsupported GLB chunks")?;
    }
    let [(0x4e4f534a, text), (0x004e4942, binary)] = chunks.as_slice() else {
        return Err("require JSON and BIN chunks".into());
    };
    need(text.len() <= MAX_JSON, "JSON byte budget")?;
    Ok((text, binary))
}

fn json_text(bytes: &[u8]) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let utf32 = if bytes.starts_with(&[0xff, 0xfe, 0, 0]) {
        Some((true, 4))
    } else if bytes.starts_with(&[0, 0, 0xfe, 0xff]) {
        Some((false, 4))
    } else if bytes.starts_with(&[0, 0, 0]) {
        Some((false, 0))
    } else if bytes.get(1..4) == Some(&[0, 0, 0]) {
        Some((true, 0))
    } else {
        None
    };
    if let Some((little, skip)) = utf32 {
        let bytes = &bytes[skip..];
        if !bytes.len().is_multiple_of(4) {
            return None;
        }
        return bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&bytes| {
                char::from_u32(if little {
                    u32::from_le_bytes(bytes)
                } else {
                    u32::from_be_bytes(bytes)
                })
            })
            .collect::<Option<String>>()
            .map(Cow::Owned);
    }
    let utf16 = if bytes.starts_with(&[0xff, 0xfe]) {
        Some((true, 2))
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        Some((false, 2))
    } else if bytes.first() == Some(&0) {
        Some((false, 0))
    } else if bytes.get(1) == Some(&0) {
        Some((true, 0))
    } else {
        None
    };
    if let Some((little, skip)) = utf16 {
        let bytes = &bytes[skip..];
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let codepoints = bytes.as_chunks::<2>().0.iter().map(|&bytes| {
            if little {
                u16::from_le_bytes(bytes)
            } else {
                u16::from_be_bytes(bytes)
            }
        });
        return char::decode_utf16(codepoints)
            .collect::<Result<String, _>>()
            .ok()
            .map(Cow::Owned);
    }
    std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
        .ok()
        .map(Cow::Borrowed)
}

fn document(bytes: &[u8]) -> Result<(Value, Option<Value>), String> {
    let text = json_text(bytes).ok_or("invalid GLB JSON")?;
    let (doc, exact) = json_input::parse_glb_document(&text).map_err(|_| "invalid GLB JSON")?;
    need(doc["asset"]["version"] == "2.0", "require glTF 2.0")?;
    let forbidden = [
        "extensionsRequired",
        "skin",
        "skins",
        "targets",
        "weights",
        "animations",
        "sparse",
    ];
    let supported_extensions = [
        "KHR_materials_emissive_strength",
        "KHR_texture_transform",
        "KHR_materials_clearcoat",
        "KHR_materials_transmission",
        "KHR_materials_ior",
        "EXT_mesh_gpu_instancing",
    ];
    let mut pending = vec![&doc];
    while let Some(item) = pending.pop() {
        if let Some(fields) = item.as_object() {
            need(
                forbidden.iter().all(|key| !fields.contains_key(*key)),
                "unsupported extension/skin/morph/animation/sparse data",
            )?;
            if let Some(used) = fields.get("extensionsUsed") {
                need(
                    used.as_array().is_some_and(|arr| {
                        arr.iter().all(|v| {
                            v.as_str()
                                .is_some_and(|name| supported_extensions.contains(&name))
                        })
                    }),
                    "unsupported extension/skin/morph/animation/sparse data",
                )?;
            }
            if let Some(exts) = fields.get("extensions") {
                need(
                    exts.as_object().is_some_and(|obj| {
                        obj.keys()
                            .all(|name| supported_extensions.contains(&name.as_str()))
                    }),
                    "unsupported extension/skin/morph/animation/sparse data",
                )?;
            }
            pending.extend(fields.values());
        } else if let Some(items) = item.as_array() {
            pending.extend(items);
        }
    }
    Ok((doc, exact))
}

fn table<'a>(doc: &'a Value, key: &str) -> Result<&'a [Value], String> {
    match doc.get(key) {
        None => Ok(&[]),
        Some(value) => value
            .as_array()
            .filter(|values| values.len() <= MAX_RECORDS && values.iter().all(Value::is_object))
            .map(Vec::as_slice)
            .ok_or_else(|| format!("invalid or excessive {key}")),
    }
}

fn field_array<'a>(item: &'a Value, key: &str, message: &str) -> Result<&'a [Value], String> {
    match item.get(key) {
        None => Ok(&[]),
        Some(value) => value
            .as_array()
            .filter(|v| v.len() <= MAX_RECORDS)
            .map(Vec::as_slice)
            .ok_or_else(|| message.into()),
    }
}

fn optional_integer(value: Option<&Value>, maximum: usize, label: &str) -> Result<usize, String> {
    value.map_or(Ok(0), |value| integer(value, maximum, label))
}

fn name<'a>(value: &'a Value, message: &str) -> Result<&'a str, String> {
    value.get("name").map_or(Ok(""), |name| {
        name.as_str()
            .filter(|name| name.chars().count() <= 256)
            .ok_or_else(|| message.into())
    })
}

fn material_references(doc: &Value, views: &[Value], materials: &[Value]) -> Result<(), String> {
    let images = table(doc, "images")?;
    let textures = table(doc, "textures")?;
    let samplers = table(doc, "samplers")?;
    for image in images {
        need(
            image.get("uri").is_none() && image.get("bufferView").is_some(),
            "external or missing image data",
        )?;
        reference(views, &image["bufferView"], "image view")?;
    }
    for texture in textures {
        reference(images, &texture["source"], "texture image")?;
        if let Some(sampler) = texture.get("sampler") {
            reference(samplers, sampler, "texture sampler")?;
        }
    }
    for material in materials {
        let pbr = material.get("pbrMetallicRoughness");
        need(pbr.is_none_or(Value::is_object), "invalid material")?;
        for (owner, key) in [
            (Some(material), "normalTexture"),
            (Some(material), "occlusionTexture"),
            (Some(material), "emissiveTexture"),
            (pbr, "baseColorTexture"),
            (pbr, "metallicRoughnessTexture"),
        ] {
            if let Some(info) = owner.and_then(|item| item.get(key)) {
                need(info.is_object(), "invalid material texture")?;
                reference(textures, &info["index"], "material texture")?;
            }
        }
    }
    Ok(())
}

struct View {
    start: usize,
    length: usize,
    stride: Option<usize>,
}

fn view(item: &Value, length: usize) -> Result<View, String> {
    need(
        item["buffer"].as_u64() == Some(0),
        "invalid buffer reference",
    )?;
    let start = optional_integer(item.get("byteOffset"), length, "view offset")?;
    let length = integer(&item["byteLength"], length - start, "view length")?;
    let stride = item
        .get("byteStride")
        .map(|value| {
            let stride = integer(value, 252, "stride")?;
            need(stride >= 4 && stride.is_multiple_of(4), "invalid stride")?;
            Ok::<_, String>(stride)
        })
        .transpose()?;
    Ok(View {
        start,
        length,
        stride,
    })
}

struct Accessor {
    component: u64,
    count: usize,
    components: usize,
    stride: usize,
    start: usize,
    normalized: bool,
    min: Option<Vec<f64>>,
    max: Option<Vec<f64>>,
}

fn accessor(item: &Value, views: &[View]) -> Result<Accessor, String> {
    let view = reference(views, &item["bufferView"], "accessor view")?;
    let components = match item["type"].as_str() {
        Some("SCALAR") => 1,
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        _ => return Err("unsupported accessor shape".into()),
    };
    let component = item["componentType"].as_u64().unwrap_or(0);
    let width = match component {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => return Err("unsupported accessor component".into()),
    };
    let count = integer(&item["count"], MAX_DECODED * 3, "accessor count")?;
    let offset = optional_integer(item.get("byteOffset"), view.length, "accessor offset")?;
    let stride = view.stride.unwrap_or(width * components);
    let start = view.start + offset;
    need(
        count > 0
            && stride >= width * components
            && stride.is_multiple_of(width)
            && offset.is_multiple_of(width)
            && start.is_multiple_of(width)
            && offset + (count - 1) * stride + width * components <= view.length,
        "invalid accessor bounds/alignment",
    )?;
    let normalized = item
        .get("normalized")
        .map_or(Ok(false), |v| v.as_bool().ok_or("invalid normalized flag"))?;
    let bound = |key| {
        item.get(key)
            .map(|v| vector(v, components, "accessor bounds"))
            .transpose()
    };
    let min = bound("min")?;
    let max = bound("max")?;
    Ok(Accessor {
        component,
        count,
        components,
        stride,
        start,
        normalized,
        min,
        max,
    })
}

struct MeshDecoder<'a> {
    bytes: &'a [u8],
    accessors: &'a [Accessor],
    materials: &'a [Value],
    positions: HashMap<usize, Vec<Point>>,
    indices: HashMap<usize, Vec<usize>>,
    decoded: usize,
    decoded_positions: usize,
    decoded_triangles: usize,
}

impl MeshDecoder<'_> {
    fn count(&mut self, count: usize) -> Result<(), String> {
        self.decoded += count;
        need(self.decoded <= MAX_DECODED * 4, "decoded accessor budget")
    }

    fn positions(&mut self, id: usize) -> Result<(), String> {
        if self.positions.contains_key(&id) {
            return Ok(());
        }
        let accessors = self.accessors;
        let a = &accessors[id];
        need(!a.normalized, "normalized geometry unsupported")?;
        need(
            a.component == 5126 && a.components == 3,
            "unsupported geometry accessor",
        )?;
        need(a.count <= MAX_DECODED, "invalid accessor count")?;
        self.count(a.count)?;
        self.decoded_positions += a.count;
        need(
            self.decoded_positions <= MAX_DECODED,
            "decoded position budget",
        )?;
        let values: Vec<Point> = (0..a.count)
            .map(|i| {
                std::array::from_fn(|j| {
                    f64::from(f32::from_bits(word(
                        self.bytes,
                        a.start + i * a.stride + 4 * j,
                    )))
                })
            })
            .collect();
        need(
            coordinates(values.iter().flatten().copied()),
            "invalid position",
        )?;
        if let Some([min, max]) = bounds(values.iter().copied()) {
            let lower = a
                .min
                .as_ref()
                .is_none_or(|bound| (0..3).all(|i| f64::from(bound[i] as f32) <= min[i]));
            let upper = a
                .max
                .as_ref()
                .is_none_or(|bound| (0..3).all(|i| f64::from(bound[i] as f32) >= max[i]));
            need(lower && upper, "invalid declared position bounds")?;
        }
        self.positions.insert(id, values);
        Ok(())
    }

    fn indices(&mut self, id: usize) -> Result<(), String> {
        if self.indices.contains_key(&id) {
            return Ok(());
        }
        let accessors = self.accessors;
        let a = &accessors[id];
        need(!a.normalized, "normalized geometry unsupported")?;
        need(
            matches!(a.component, 5121 | 5123 | 5125) && a.components == 1,
            "unsupported geometry accessor",
        )?;
        self.count(a.count)?;
        let values = (0..a.count)
            .map(|i| {
                let start = a.start + i * a.stride;
                match a.component {
                    5121 => usize::from(self.bytes[start]),
                    5123 => usize::from(u16::from_le_bytes(
                        self.bytes[start..start + 2].try_into().unwrap(),
                    )),
                    5125 => word(self.bytes, start) as usize,
                    _ => unreachable!(),
                }
            })
            .collect();
        self.indices.insert(id, values);
        Ok(())
    }

    fn mesh(&mut self, mesh: &Value) -> Result<Vec<Triangle>, String> {
        let primitives = field_array(mesh, "primitives", "invalid primitives")?;
        need(!primitives.is_empty(), "invalid primitives")?;
        let mut result = Vec::new();
        for primitive in primitives {
            need(
                primitive.is_object()
                    && primitive
                        .get("mode")
                        .is_none_or(|mode| mode.as_u64() == Some(4)),
                "only TRIANGLES supported",
            )?;
            let attributes = primitive["attributes"]
                .as_object()
                .filter(|map| map.contains_key("POSITION"))
                .ok_or("missing POSITION")?;
            for value in attributes.values() {
                reference(self.accessors, value, "attribute accessor")?;
            }
            if let Some(material) = primitive.get("material") {
                reference(self.materials, material, "material")?;
            }
            let position = index(self.accessors, &attributes["POSITION"], "accessor")?;
            self.positions(position)?;
            let indices = primitive
                .get("indices")
                .map(|value| {
                    let id = index(self.accessors, value, "accessor")?;
                    self.indices(id)?;
                    Ok::<_, String>(id)
                })
                .transpose()?;
            let points = &self.positions[&position];
            let indices = indices.map(|id| self.indices[&id].as_slice());
            let index_count = indices.map_or(points.len(), <[usize]>::len);
            need(
                index_count.is_multiple_of(3)
                    && indices.is_none_or(|indices| indices.iter().all(|&i| i < points.len())),
                "invalid triangle indices",
            )?;
            self.decoded_triangles += index_count / 3;
            need(
                self.decoded_triangles <= MAX_DECODED,
                "decoded triangle budget",
            )?;
            result.extend((0..index_count / 3).map(|t| {
                std::array::from_fn(|j| {
                    let i = 3 * t + j;
                    points[indices.map_or(i, |indices| indices[i])]
                })
            }));
        }
        Ok(result)
    }
}

struct Node<'a> {
    name: &'a str,
    matrix: Matrix,
    mesh: Option<usize>,
    children: Vec<usize>,
}

fn roots(item: &Value, nodes: &[Value]) -> Result<Vec<usize>, String> {
    field_array(item, "nodes", "invalid scene roots")?
        .iter()
        .map(|value| index(nodes, value, "scene root"))
        .collect()
}

fn scene(
    doc: &Value,
    node_values: &[Value],
    exact_nodes: Option<&[Value]>,
    scenes: &[Value],
    meshes: &[Vec<Triangle>],
    mesh_names: &[&str],
    decoded_triangles: usize,
) -> Result<Value, String> {
    let scene_roots: Vec<_> = scenes
        .iter()
        .map(|item| roots(item, node_values))
        .collect::<Result<_, _>>()?;
    let mut parents = vec![0; node_values.len()];
    let mut nodes = Vec::new();
    for (i, item) in node_values.iter().enumerate() {
        let matrix = matrix(item, exact_nodes.map(|nodes| &nodes[i]))?;
        let mesh = item
            .get("mesh")
            .map(|value| index(meshes, value, "node mesh"))
            .transpose()?;
        let mut children = Vec::new();
        for value in field_array(item, "children", "invalid children")? {
            let child = index(node_values, value, "child")?;
            parents[child] += 1;
            need(parents[child] == 1, "node has multiple parents")?;
            children.push(child);
        }
        nodes.push(Node {
            name: name(item, "invalid node name")?,
            matrix,
            mesh,
            children,
        });
    }
    let mut indegree = parents.clone();
    let mut pending: Vec<_> = (0..nodes.len()).filter(|&i| indegree[i] == 0).collect();
    let mut processed = 0;
    while let Some(i) = pending.pop() {
        processed += 1;
        for &child in &nodes[i].children {
            indegree[child] -= 1;
            if indegree[child] == 0 {
                pending.push(child);
            }
        }
    }
    need(processed == nodes.len(), "node hierarchy cycle")?;
    let active = doc.get("scene").unwrap_or(&Value::Null);
    let roots = if doc.get("scene").is_some() {
        reference(&scene_roots, active, "active scene")?
    } else {
        scene_roots.first().ok_or("invalid active scene")?
    };
    need(
        roots.iter().all(|&root| parents[root] == 0),
        "scene root has parent",
    )?;
    let mut todo: Vec<_> = roots.iter().rev().map(|&i| (i, IDENTITY)).collect();
    let mut visited = vec![false; nodes.len()];
    let mut drawn = 0;
    let mut instances = Vec::new();
    let mut issues = Vec::new();
    let mut all_bounds = Vec::new();
    while let Some((i, parent)) = todo.pop() {
        need(!visited[i], "cycle or repeated scene node")?;
        visited[i] = true;
        let node = &nodes[i];
        let world = multiply(parent, node.matrix)?;
        todo.extend(node.children.iter().rev().map(|&child| (child, world)));
        let Some(mesh) = node.mesh else { continue };
        let source = &meshes[mesh];
        drawn += source.len();
        need(
            drawn <= MAX_DRAWN && instances.len() < MAX_INSTANCES,
            "drawn scene budget",
        )?;
        let det = determinant(world);
        need(det.is_finite() && det != 0., "singular global transform")?;
        let mut triangles = Vec::with_capacity(source.len());
        for &[a, b, c] in source {
            // Normalize glTF's reflected front-face convention before topology.
            let [b, c] = if det > 0. { [b, c] } else { [c, b] };
            triangles.push([
                world_point(world, a)?,
                world_point(world, b)?,
                world_point(world, c)?,
            ]);
        }
        let instance_bounds = bounds(triangles.iter().flatten().copied());
        all_bounds.extend(instance_bounds.into_iter().flatten());
        let counts = topology(&triangles);
        for key in [
            "nonmanifold_edges",
            "nonmanifold_vertices",
            "winding_conflicts",
            "degenerate_triangles",
            "duplicate_triangles",
        ] {
            if counts[key].as_u64().unwrap() != 0 {
                issues.push(json!({"node":i,"code":key,"count":counts[key]}));
            }
        }
        instances.push(
            json!({"node":i,"name":node.name,"mesh":mesh,"mesh_name":mesh_names[mesh],
            "bounds":report_bounds(instance_bounds),"counts":counts}),
        );
    }
    if drawn == 0 {
        issues.push(json!({"code":"empty_scene","count":1}));
    }
    Ok(
        json!({"ok":issues.is_empty(),"coordinate_system":"native_z_up_metres",
        "bounds":report_bounds(bounds(all_bounds)),"counts":{"instances":instances.len(),
        "drawn_triangles":drawn,"decoded_triangles":decoded_triangles},"instances":instances,"issues":issues}),
    )
}

/// Inspect the active static GLB scene in native Z-up metres.
pub fn check_glb(path: &Path) -> Result<Value, String> {
    let mut data = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_| "cannot read GLB")?;
    check_bytes(&data)
}

/// Inspect bounded in-memory GLB bytes with the same geometry checks as [`check_glb`].
/// This does not certify texture packaging or exact UV/normal attribute fidelity.
pub fn check_glb_bytes(data: &[u8]) -> Result<Value, String> {
    check_bytes(data)
}

fn check_bytes(data: &[u8]) -> Result<Value, String> {
    let (text, binary) = chunks(data)?;
    let (doc, exact) = document(text)?;
    let buffers = table(&doc, "buffers")?;
    let view_values = table(&doc, "bufferViews")?;
    let accessor_values = table(&doc, "accessors")?;
    let mesh_values = table(&doc, "meshes")?;
    let nodes = table(&doc, "nodes")?;
    let scenes = table(&doc, "scenes")?;
    let materials = table(&doc, "materials")?;
    need(
        buffers.len() == 1 && buffers[0].get("uri").is_none(),
        "require one embedded buffer",
    )?;
    let length = integer(&buffers[0]["byteLength"], binary.len(), "buffer length")?;
    need(binary.len() - length <= 3, "invalid BIN padding")?;
    material_references(&doc, view_values, materials)?;
    let views: Vec<_> = view_values
        .iter()
        .map(|item| view(item, length))
        .collect::<Result<_, _>>()?;
    let accessors: Vec<_> = accessor_values
        .iter()
        .map(|item| accessor(item, &views))
        .collect::<Result<_, _>>()?;
    let mesh_names: Vec<_> = mesh_values
        .iter()
        .map(|item| name(item, "invalid mesh name"))
        .collect::<Result<_, _>>()?;
    let mut decoder = MeshDecoder {
        bytes: binary,
        accessors: &accessors,
        materials,
        positions: HashMap::new(),
        indices: HashMap::new(),
        decoded: 0,
        decoded_positions: 0,
        decoded_triangles: 0,
    };
    let meshes = mesh_values
        .iter()
        .map(|mesh| decoder.mesh(mesh))
        .collect::<Result<Vec<_>, _>>()?;
    scene(
        &doc,
        nodes,
        exact
            .as_ref()
            .and_then(|doc| doc["nodes"].as_array())
            .map(Vec::as_slice),
        scenes,
        &meshes,
        &mesh_names,
        decoder.decoded_triangles,
    )
}
