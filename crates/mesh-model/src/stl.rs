//! Deterministic binary and ASCII STL export and binary STL verification.
use crate::{ModelError, PolyMesh, cross, dot, invalid, sub, triangulate, unsupported, validate};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

const BINARY_HEADER_BYTES: usize = 80;
const BINARY_PREAMBLE_BYTES: usize = 84;
const BINARY_TRIANGLE_BYTES: usize = 50;
const BINARY_HEADER_PREFIX: &[u8] = b"Mold binary STL: ";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StlSummary {
    pub triangle_count: u32,
    pub bounds: ([f32; 3], [f32; 3]),
}

#[inline]
fn normalize_zero(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
}

fn triangle_normal(v0: [f32; 3], v1: [f32; 3], v2: [f32; 3]) -> [f32; 3] {
    let n = cross(sub(v1, v0), sub(v2, v0));
    let len = dot(n, n).sqrt();
    if len > 0.0 && len.is_finite() {
        let unit = std::array::from_fn(|k| normalize_zero((n[k] / len) as f32));
        if unit.iter().all(|c| c.is_finite()) {
            return unit;
        }
    }
    [0.0, 0.0, 0.0]
}

fn build_binary_header(header: &str) -> [u8; BINARY_HEADER_BYTES] {
    let mut buf = [b' '; BINARY_HEADER_BYTES];
    buf[..BINARY_HEADER_PREFIX.len()].copy_from_slice(BINARY_HEADER_PREFIX);
    for (slot, ch) in buf[BINARY_HEADER_PREFIX.len()..]
        .iter_mut()
        .zip(header.chars())
    {
        *slot = if ch.is_ascii_graphic() || ch == ' ' {
            ch as u8
        } else {
            b' '
        };
    }
    buf
}

fn sanitize_solid_name(solid_name: &str) -> String {
    let sanitized: String = solid_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('_');
    if trimmed.is_empty() {
        "mold".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

pub fn to_binary_stl(mesh: &PolyMesh, header: &str) -> Result<Vec<u8>, ModelError> {
    validate(mesh)?;
    let tri = triangulate(mesh)?;
    if tri.mesh.triangles.is_empty() {
        return Err(invalid("STL export requires a nonempty mesh"));
    }
    let tri_count = u32::try_from(tri.mesh.triangles.len())
        .map_err(|_| unsupported("STL triangle count exceeds u32::MAX"))?;

    let total_bytes = tri
        .mesh
        .triangles
        .len()
        .checked_mul(BINARY_TRIANGLE_BYTES)
        .and_then(|n| n.checked_add(BINARY_PREAMBLE_BYTES))
        .ok_or_else(|| unsupported("STL byte size overflows usize"))?;
    let mut out = Vec::with_capacity(total_bytes);
    out.extend_from_slice(&build_binary_header(header));
    out.extend_from_slice(&tri_count.to_le_bytes());

    for &[i0, i1, i2] in &tri.mesh.triangles {
        let v0 = tri.mesh.positions[i0 as usize];
        let v1 = tri.mesh.positions[i1 as usize];
        let v2 = tri.mesh.positions[i2 as usize];
        let n = triangle_normal(v0, v1, v2);
        for vec in [n, v0, v1, v2] {
            for coord in vec {
                out.extend_from_slice(&coord.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(out)
}

pub fn to_ascii_stl(mesh: &PolyMesh, solid_name: &str) -> Result<String, ModelError> {
    validate(mesh)?;
    let tri = triangulate(mesh)?;
    if tri.mesh.triangles.is_empty() {
        return Err(invalid("STL export requires a nonempty mesh"));
    }
    let name = sanitize_solid_name(solid_name);
    let mut out = String::with_capacity(64 + tri.mesh.triangles.len() * 192);
    let _ = writeln!(out, "solid {name}");
    for &[i0, i1, i2] in &tri.mesh.triangles {
        let v0 = tri.mesh.positions[i0 as usize].map(normalize_zero);
        let v1 = tri.mesh.positions[i1 as usize].map(normalize_zero);
        let v2 = tri.mesh.positions[i2 as usize].map(normalize_zero);
        let n = triangle_normal(v0, v1, v2);
        let _ = writeln!(out, "  facet normal {} {} {}", n[0], n[1], n[2]);
        let _ = writeln!(out, "    outer loop");
        let _ = writeln!(out, "      vertex {} {} {}", v0[0], v0[1], v0[2]);
        let _ = writeln!(out, "      vertex {} {} {}", v1[0], v1[1], v1[2]);
        let _ = writeln!(out, "      vertex {} {} {}", v2[0], v2[1], v2[2]);
        let _ = writeln!(out, "    endloop");
        let _ = writeln!(out, "  endfacet");
    }
    let _ = writeln!(out, "endsolid {name}");
    Ok(out)
}

pub fn verify_binary_stl(bytes: &[u8]) -> Result<StlSummary, ModelError> {
    if bytes.len() < BINARY_PREAMBLE_BYTES {
        return Err(invalid("binary STL is shorter than 84-byte preamble"));
    }
    let tri_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
    if tri_count == 0 {
        return Err(invalid("binary STL contains zero triangles"));
    }
    let expected_len = (tri_count as usize)
        .checked_mul(BINARY_TRIANGLE_BYTES)
        .and_then(|n| n.checked_add(BINARY_PREAMBLE_BYTES))
        .ok_or_else(|| invalid("binary STL triangle count overflows length"))?;
    if bytes.len() != expected_len {
        return Err(invalid(format!(
            "binary STL byte length {} does not match header count {} (expected {})",
            bytes.len(),
            tri_count,
            expected_len
        )));
    }

    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for record in bytes[BINARY_PREAMBLE_BYTES..]
        .as_chunks::<BINARY_TRIANGLE_BYTES>()
        .0
    {
        let words = record[..48].as_chunks::<4>().0;
        for &word in &words[..3] {
            if !f32::from_le_bytes(word).is_finite() {
                return Err(invalid("binary STL contains nonfinite facet normal"));
            }
        }
        for vertex_words in words[3..12].as_chunks::<3>().0 {
            for ((&word, min_slot), max_slot) in vertex_words.iter().zip(&mut min).zip(&mut max) {
                let value = f32::from_le_bytes(word);
                if !value.is_finite() {
                    return Err(invalid("binary STL contains nonfinite vertex coordinate"));
                }
                *min_slot = min_slot.min(value);
                *max_slot = max_slot.max(value);
            }
        }
    }

    Ok(StlSummary {
        triangle_count: tri_count,
        bounds: (min, max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Operation, Primitive, evaluate_reference, plan, primitive_mesh, rebuild_edges};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        primitive_mesh(&mut mesh, &Primitive::Box { size }).unwrap();
        rebuild_edges(&mut mesh).unwrap();
        mesh
    }

    #[test]
    fn binary_and_ascii_stl_box_roundtrip() {
        let mesh = make_box([2.0, 3.0, 4.0]);

        let bin = to_binary_stl(&mesh, "solid should_not_prefix_header\nline2").unwrap();
        assert!(bin.starts_with(BINARY_HEADER_PREFIX));
        assert!(!bin.starts_with(b"solid "));
        assert_eq!(bin.len(), 84 + 12 * 50);

        let summary = verify_binary_stl(&bin).unwrap();
        assert_eq!(summary.triangle_count, 12);
        assert_eq!(summary.bounds, ([-1.0, -1.5, -2.0], [1.0, 1.5, 2.0]));

        let ascii = to_ascii_stl(&mesh, "unit box 01").unwrap();
        assert!(ascii.starts_with("solid unit_box_01\n"));
        assert!(ascii.ends_with("endsolid unit_box_01\n"));
        assert_eq!(ascii.matches("facet normal ").count(), 12);
        assert_eq!(ascii.matches("      vertex ").count(), 36);
    }

    #[test]
    fn binary_and_ascii_stl_beveled_solid_and_validation_errors() {
        let base = make_box([2.0, 2.0, 2.0]);
        let edge = *base.edges.keys().next().unwrap();
        let bevel_plan = plan(&base, &Operation::Bevel { edge, width: 0.25 }).unwrap();
        let beveled = evaluate_reference(&bevel_plan).unwrap();

        let bin = to_binary_stl(&beveled, "beveled cube").unwrap();
        let summary = verify_binary_stl(&bin).unwrap();
        assert!(summary.triangle_count > 12);
        assert_eq!(summary.bounds, ([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]));

        let ascii = to_ascii_stl(&beveled, "   ").unwrap();
        assert!(ascii.starts_with("solid mold\n"));
        assert!(ascii.ends_with("endsolid mold\n"));
        assert_eq!(
            ascii.matches("facet normal ").count(),
            summary.triangle_count as usize
        );

        let empty = PolyMesh::default();
        assert!(to_binary_stl(&empty, "empty").is_err());
        assert!(to_ascii_stl(&empty, "empty").is_err());

        // Truncated STL fails verification.
        assert!(verify_binary_stl(&bin[..83]).is_err());
        assert!(verify_binary_stl(&bin[..bin.len() - 1]).is_err());

        // NaN normal fails verification.
        let mut nan_normal = bin.clone();
        nan_normal[84..88].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(verify_binary_stl(&nan_normal).is_err());

        // NaN vertex fails verification.
        let mut nan_vertex = bin.clone();
        nan_vertex[96..100].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(verify_binary_stl(&nan_vertex).is_err());
    }
}
