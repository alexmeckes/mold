//! Compact lossless little-endian binary codec for [`PolyMesh`].
//!
//! Preserves every field of [`PolyMesh`] bit-for-bit, including IEEE-754 bit
//! patterns (such as `-0.0`), topology IDs, holes, declared quad diagonals,
//! shading, edge creases/seams, and `game::Attributes` (`uv1` and `colors`).
//!
//! Decoding enforces strict structural and allocation bounds before reserving
//! memory so untrusted or truncated binary inputs cannot trigger panics or OOM.

use crate::{
    EdgeId, FaceId, FaceShading, ModelError, PolyEdge, PolyFace, PolyMesh, QuadDiagonal, VertexId,
    game, invalid,
};
use std::collections::BTreeMap;

pub const MAX_VERTICES: usize = 2_000_000;
pub const MAX_FACES: usize = 2_000_000;
pub const MAX_EDGES: usize = 4_000_000;
pub const MAX_FACE_CORNERS: usize = 4_096;
pub const MAX_FACE_HOLES: usize = 256;
pub const MAX_HOLE_NAME_BYTES: usize = 256;
pub const MAX_TOTAL_CORNERS: usize = 8_000_000;

const VERTEX_BYTES: usize = 8 + 3 * 4;
const MIN_FACE_BYTES: usize = 8 + 4 + 1 + 1 + 4 + 4 + 4 + 4;
const EDGE_BYTES: usize = 8 + 2 * 8 + 4 + 1;
const MIN_ATTR_ENTRY_BYTES: usize = 8 + 4;

fn write_u8(out: &mut Vec<u8>, value: u8) {
    out.push(value);
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_len(out: &mut Vec<u8>, len: usize, max: usize, label: &str) -> Result<(), ModelError> {
    if len > max {
        return Err(invalid(format!(
            "{label} count {len} exceeds maximum {max}"
        )));
    }
    let count =
        u32::try_from(len).map_err(|_| invalid(format!("{label} count {len} exceeds u32")))?;
    write_u32(out, count);
    Ok(())
}

fn write_finite_f32(out: &mut Vec<u8>, value: f32, label: &str) -> Result<(), ModelError> {
    if !value.is_finite() {
        return Err(invalid(format!("non-finite {label} in binary mesh encode")));
    }
    write_u32(out, value.to_bits());
    Ok(())
}

fn encode_poly_mesh_inner(mesh: &PolyMesh, out: &mut Vec<u8>) -> Result<(), ModelError> {
    let est_bytes = 8usize
        .saturating_add(4)
        .saturating_add(mesh.vertices.len().saturating_mul(VERTEX_BYTES))
        .saturating_add(4)
        .saturating_add(mesh.faces.len().saturating_mul(MIN_FACE_BYTES + 64))
        .saturating_add(4)
        .saturating_add(mesh.edges.len().saturating_mul(EDGE_BYTES))
        .saturating_add(4)
        .saturating_add(mesh.game_attributes.uv1.len().saturating_mul(48))
        .saturating_add(4)
        .saturating_add(mesh.game_attributes.colors.len().saturating_mul(80));
    out.reserve(est_bytes.min(64 * 1024 * 1024));

    write_u64(out, mesh.next_id);

    write_len(out, mesh.vertices.len(), MAX_VERTICES, "vertex")?;
    for (&VertexId(id), &pos) in &mesh.vertices {
        if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
            return Err(invalid(
                "non-finite vertex coordinate in binary mesh encode",
            ));
        }
        let mut rec = [0u8; VERTEX_BYTES];
        rec[0..8].copy_from_slice(&id.to_le_bytes());
        rec[8..12].copy_from_slice(&pos[0].to_bits().to_le_bytes());
        rec[12..16].copy_from_slice(&pos[1].to_bits().to_le_bytes());
        rec[16..20].copy_from_slice(&pos[2].to_bits().to_le_bytes());
        out.extend_from_slice(&rec);
    }

    write_len(out, mesh.faces.len(), MAX_FACES, "face")?;
    let mut total_face_corners = 0usize;
    for (&FaceId(id), face) in &mesh.faces {
        write_u64(out, id);
        write_u32(out, face.material);
        let shading = match face.shading {
            FaceShading::Flat => 0u8,
            FaceShading::Smooth => 1u8,
        };
        write_u8(out, shading);
        let quad_diagonal = match face.quad_diagonal {
            None => 0u8,
            Some(QuadDiagonal::ZeroTwo) => 1u8,
            Some(QuadDiagonal::OneThree) => 2u8,
        };
        write_u8(out, quad_diagonal);

        total_face_corners = total_face_corners
            .checked_add(face.vertices.len())
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total face corner count exceeds binary codec limit"))?;
        write_len(out, face.vertices.len(), MAX_FACE_CORNERS, "face vertex")?;
        for &VertexId(v) in &face.vertices {
            write_u64(out, v);
        }

        write_len(out, face.corner_uvs.len(), MAX_FACE_CORNERS, "corner UV")?;
        for &uv in &face.corner_uvs {
            write_finite_f32(out, uv[0], "corner UV")?;
            write_finite_f32(out, uv[1], "corner UV")?;
        }

        write_len(out, face.hole_starts.len(), MAX_FACE_HOLES, "hole start")?;
        for &start in &face.hole_starts {
            write_u32(out, start);
        }

        write_len(out, face.hole_names.len(), MAX_FACE_HOLES, "hole name")?;
        for name in &face.hole_names {
            let name_bytes = name.as_bytes();
            write_len(out, name_bytes.len(), MAX_HOLE_NAME_BYTES, "hole name byte")?;
            out.extend_from_slice(name_bytes);
        }
    }

    write_len(out, mesh.edges.len(), MAX_EDGES, "edge")?;
    for (&EdgeId(id), edge) in &mesh.edges {
        if !edge.crease.is_finite() {
            return Err(invalid("non-finite edge crease in binary mesh encode"));
        }
        let mut rec = [0u8; EDGE_BYTES];
        rec[0..8].copy_from_slice(&id.to_le_bytes());
        rec[8..16].copy_from_slice(&edge.vertices[0].0.to_le_bytes());
        rec[16..24].copy_from_slice(&edge.vertices[1].0.to_le_bytes());
        rec[24..28].copy_from_slice(&edge.crease.to_bits().to_le_bytes());
        rec[28] = u8::from(edge.seam);
        out.extend_from_slice(&rec);
    }

    write_len(out, mesh.game_attributes.uv1.len(), MAX_FACES, "uv1 face")?;
    let mut total_uv1_corners = 0usize;
    for (&FaceId(id), uvs) in &mesh.game_attributes.uv1 {
        total_uv1_corners = total_uv1_corners
            .checked_add(uvs.len())
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total uv1 corner count exceeds binary codec limit"))?;
        write_u64(out, id);
        write_len(out, uvs.len(), MAX_FACE_CORNERS, "uv1 corner")?;
        for &uv in uvs {
            write_finite_f32(out, uv[0], "uv1 coordinate")?;
            write_finite_f32(out, uv[1], "uv1 coordinate")?;
        }
    }

    write_len(
        out,
        mesh.game_attributes.colors.len(),
        MAX_FACES,
        "color face",
    )?;
    let mut total_color_corners = 0usize;
    for (&FaceId(id), colors) in &mesh.game_attributes.colors {
        total_color_corners = total_color_corners
            .checked_add(colors.len())
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total color corner count exceeds binary codec limit"))?;
        write_u64(out, id);
        write_len(out, colors.len(), MAX_FACE_CORNERS, "color corner")?;
        for &rgba in colors {
            for channel in rgba {
                write_finite_f32(out, channel, "color channel")?;
            }
        }
    }

    Ok(())
}

/// Encode `mesh` in compact little-endian binary form, appending to `out`.
/// On error, `out` is rolled back to its original length.
pub fn encode_poly_mesh(mesh: &PolyMesh, out: &mut Vec<u8>) -> Result<(), ModelError> {
    let start_len = out.len();
    if let Err(err) = encode_poly_mesh_inner(mesh, out) {
        out.truncate(start_len);
        return Err(err);
    }
    Ok(())
}

fn read_slice<'a>(bytes: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8], ModelError> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| invalid("binary mesh cursor overflow"))?;
    if end > bytes.len() {
        return Err(invalid("unexpected EOF while decoding binary mesh"));
    }
    let slice = &bytes[*cursor..end];
    *cursor = end;
    Ok(slice)
}

fn decode_u32(slice: &[u8]) -> u32 {
    u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
}

fn decode_u64(slice: &[u8]) -> u64 {
    u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ])
}

fn decode_finite_f32(slice: &[u8], label: &str) -> Result<f32, ModelError> {
    let value = f32::from_bits(decode_u32(slice));
    if !value.is_finite() {
        return Err(invalid(format!("non-finite {label} in binary mesh decode")));
    }
    Ok(value)
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, ModelError> {
    Ok(decode_u32(read_slice(bytes, cursor, 4)?))
}

fn read_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64, ModelError> {
    Ok(decode_u64(read_slice(bytes, cursor, 8)?))
}

fn read_bounded_count(
    bytes: &[u8],
    cursor: &mut usize,
    max: usize,
    min_elem_bytes: usize,
    label: &str,
) -> Result<usize, ModelError> {
    let count = read_u32(bytes, cursor)? as usize;
    if count > max {
        return Err(invalid(format!(
            "binary mesh {label} count {count} exceeds maximum {max}"
        )));
    }
    let remaining = bytes.len().saturating_sub(*cursor);
    if count
        .checked_mul(min_elem_bytes)
        .is_none_or(|need| need > remaining)
    {
        return Err(invalid(format!(
            "truncated binary mesh: {label} count {count} exceeds remaining {remaining} bytes"
        )));
    }
    Ok(count)
}

fn check_sorted_key(prev: &mut Option<u64>, current: u64, label: &str) -> Result<(), ModelError> {
    if let Some(last) = *prev
        && current <= last
    {
        return Err(invalid(format!(
            "binary mesh {label} IDs must be strictly sorted and unique"
        )));
    }
    *prev = Some(current);
    Ok(())
}

/// Decode one [`PolyMesh`] from `bytes` starting at `*cursor`, advancing `*cursor`
/// past the decoded payload.
pub fn decode_poly_mesh(bytes: &[u8], cursor: &mut usize) -> Result<PolyMesh, ModelError> {
    if *cursor > bytes.len() {
        return Err(invalid("binary mesh cursor out of bounds"));
    }

    let next_id = read_u64(bytes, cursor)?;

    let vertex_count = read_bounded_count(bytes, cursor, MAX_VERTICES, VERTEX_BYTES, "vertex")?;
    let mut vertices = BTreeMap::new();
    let mut prev_vertex = None;
    let vertex_bytes = read_slice(bytes, cursor, vertex_count * VERTEX_BYTES)?;
    for chunk in vertex_bytes.as_chunks::<VERTEX_BYTES>().0 {
        let id = decode_u64(&chunk[0..8]);
        check_sorted_key(&mut prev_vertex, id, "vertex")?;
        let x = decode_finite_f32(&chunk[8..12], "vertex coordinate")?;
        let y = decode_finite_f32(&chunk[12..16], "vertex coordinate")?;
        let z = decode_finite_f32(&chunk[16..20], "vertex coordinate")?;
        vertices.insert(VertexId(id), [x, y, z]);
    }

    let face_count = read_bounded_count(bytes, cursor, MAX_FACES, MIN_FACE_BYTES, "face")?;
    let mut faces = BTreeMap::new();
    let mut prev_face = None;
    let mut total_face_corners = 0usize;
    for _ in 0..face_count {
        let hdr = read_slice(bytes, cursor, 14)?;
        let id = decode_u64(&hdr[0..8]);
        check_sorted_key(&mut prev_face, id, "face")?;
        let material = decode_u32(&hdr[8..12]);
        let shading = match hdr[12] {
            0 => FaceShading::Flat,
            1 => FaceShading::Smooth,
            other => {
                return Err(invalid(format!(
                    "invalid face shading tag {other} in binary mesh"
                )));
            }
        };
        let quad_diagonal = match hdr[13] {
            0 => None,
            1 => Some(QuadDiagonal::ZeroTwo),
            2 => Some(QuadDiagonal::OneThree),
            other => {
                return Err(invalid(format!(
                    "invalid quad diagonal tag {other} in binary mesh"
                )));
            }
        };

        let v_count = read_bounded_count(bytes, cursor, MAX_FACE_CORNERS, 8, "face vertex")?;
        total_face_corners = total_face_corners
            .checked_add(v_count)
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total face corner count exceeds binary codec limit"))?;
        let mut face_vertices = Vec::with_capacity(v_count);
        for chunk in read_slice(bytes, cursor, v_count * 8)?.as_chunks::<8>().0 {
            face_vertices.push(VertexId(decode_u64(chunk)));
        }

        let uv_count = read_bounded_count(bytes, cursor, MAX_FACE_CORNERS, 8, "corner UV")?;
        let mut corner_uvs = Vec::with_capacity(uv_count);
        for chunk in read_slice(bytes, cursor, uv_count * 8)?.as_chunks::<8>().0 {
            let u = decode_finite_f32(&chunk[0..4], "corner UV")?;
            let v = decode_finite_f32(&chunk[4..8], "corner UV")?;
            corner_uvs.push([u, v]);
        }

        let hole_start_count = read_bounded_count(bytes, cursor, MAX_FACE_HOLES, 4, "hole start")?;
        let mut hole_starts = Vec::with_capacity(hole_start_count);
        for chunk in read_slice(bytes, cursor, hole_start_count * 4)?
            .as_chunks::<4>()
            .0
        {
            hole_starts.push(decode_u32(chunk));
        }

        let hole_name_count = read_bounded_count(bytes, cursor, MAX_FACE_HOLES, 4, "hole name")?;
        let mut hole_names = Vec::with_capacity(hole_name_count);
        for _ in 0..hole_name_count {
            let byte_len =
                read_bounded_count(bytes, cursor, MAX_HOLE_NAME_BYTES, 1, "hole name byte")?;
            let raw = read_slice(bytes, cursor, byte_len)?;
            let name = std::str::from_utf8(raw)
                .map_err(|_| invalid("non-UTF-8 hole name in binary mesh"))?
                .to_owned();
            hole_names.push(name);
        }

        faces.insert(
            FaceId(id),
            PolyFace {
                quad_diagonal,
                shading,
                vertices: face_vertices,
                corner_uvs,
                material,
                hole_starts,
                hole_names,
            },
        );
    }

    let edge_count = read_bounded_count(bytes, cursor, MAX_EDGES, EDGE_BYTES, "edge")?;
    let mut edges = BTreeMap::new();
    let mut prev_edge = None;
    let edge_bytes = read_slice(bytes, cursor, edge_count * EDGE_BYTES)?;
    for chunk in edge_bytes.as_chunks::<EDGE_BYTES>().0 {
        let id = decode_u64(&chunk[0..8]);
        check_sorted_key(&mut prev_edge, id, "edge")?;
        let v0 = VertexId(decode_u64(&chunk[8..16]));
        let v1 = VertexId(decode_u64(&chunk[16..24]));
        let crease = decode_finite_f32(&chunk[24..28], "edge crease")?;
        let seam = match chunk[28] {
            0 => false,
            1 => true,
            other => {
                return Err(invalid(format!(
                    "invalid edge seam tag {other} in binary mesh"
                )));
            }
        };
        edges.insert(
            EdgeId(id),
            PolyEdge {
                vertices: [v0, v1],
                seam,
                crease,
            },
        );
    }

    let uv1_count = read_bounded_count(bytes, cursor, MAX_FACES, MIN_ATTR_ENTRY_BYTES, "uv1 face")?;
    let mut uv1 = BTreeMap::new();
    let mut prev_uv1 = None;
    let mut total_uv1_corners = 0usize;
    for _ in 0..uv1_count {
        let id = read_u64(bytes, cursor)?;
        check_sorted_key(&mut prev_uv1, id, "uv1 face")?;
        let count = read_bounded_count(bytes, cursor, MAX_FACE_CORNERS, 8, "uv1 corner")?;
        total_uv1_corners = total_uv1_corners
            .checked_add(count)
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total uv1 corner count exceeds binary codec limit"))?;
        let mut values = Vec::with_capacity(count);
        for chunk in read_slice(bytes, cursor, count * 8)?.as_chunks::<8>().0 {
            let u = decode_finite_f32(&chunk[0..4], "uv1 coordinate")?;
            let v = decode_finite_f32(&chunk[4..8], "uv1 coordinate")?;
            values.push([u, v]);
        }
        uv1.insert(FaceId(id), values);
    }

    let color_count =
        read_bounded_count(bytes, cursor, MAX_FACES, MIN_ATTR_ENTRY_BYTES, "color face")?;
    let mut colors = BTreeMap::new();
    let mut prev_color = None;
    let mut total_color_corners = 0usize;
    for _ in 0..color_count {
        let id = read_u64(bytes, cursor)?;
        check_sorted_key(&mut prev_color, id, "color face")?;
        let count = read_bounded_count(bytes, cursor, MAX_FACE_CORNERS, 16, "color corner")?;
        total_color_corners = total_color_corners
            .checked_add(count)
            .filter(|&n| n <= MAX_TOTAL_CORNERS)
            .ok_or_else(|| invalid("total color corner count exceeds binary codec limit"))?;
        let mut values = Vec::with_capacity(count);
        for chunk in read_slice(bytes, cursor, count * 16)?.as_chunks::<16>().0 {
            let r = decode_finite_f32(&chunk[0..4], "color channel")?;
            let g = decode_finite_f32(&chunk[4..8], "color channel")?;
            let b = decode_finite_f32(&chunk[8..12], "color channel")?;
            let a = decode_finite_f32(&chunk[12..16], "color channel")?;
            values.push([r, g, b, a]);
        }
        colors.insert(FaceId(id), values);
    }

    Ok(PolyMesh {
        game_attributes: game::Attributes { colors, uv1 },
        vertices,
        faces,
        edges,
        next_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_bit_exact_mesh(a: &PolyMesh, b: &PolyMesh) {
        assert_eq!(a.next_id, b.next_id);
        assert_eq!(a.vertices.len(), b.vertices.len());
        for ((ka, va), (kb, vb)) in a.vertices.iter().zip(&b.vertices) {
            assert_eq!(ka, kb);
            assert_eq!(va.map(f32::to_bits), vb.map(f32::to_bits));
        }
        assert_eq!(a.faces.len(), b.faces.len());
        for ((ka, fa), (kb, fb)) in a.faces.iter().zip(&b.faces) {
            assert_eq!(ka, kb);
            assert_eq!(fa.material, fb.material);
            assert_eq!(fa.shading, fb.shading);
            assert_eq!(fa.quad_diagonal, fb.quad_diagonal);
            assert_eq!(fa.vertices, fb.vertices);
            assert_eq!(fa.hole_starts, fb.hole_starts);
            assert_eq!(fa.hole_names, fb.hole_names);
            assert_eq!(fa.corner_uvs.len(), fb.corner_uvs.len());
            for (ua, ub) in fa.corner_uvs.iter().zip(&fb.corner_uvs) {
                assert_eq!(ua.map(f32::to_bits), ub.map(f32::to_bits));
            }
        }
        assert_eq!(a.edges.len(), b.edges.len());
        for ((ka, ea), (kb, eb)) in a.edges.iter().zip(&b.edges) {
            assert_eq!(ka, kb);
            assert_eq!(ea.vertices, eb.vertices);
            assert_eq!(ea.seam, eb.seam);
            assert_eq!(ea.crease.to_bits(), eb.crease.to_bits());
        }
        assert_eq!(a.game_attributes.uv1.len(), b.game_attributes.uv1.len());
        for ((ka, va), (kb, vb)) in a.game_attributes.uv1.iter().zip(&b.game_attributes.uv1) {
            assert_eq!(ka, kb);
            assert_eq!(va.len(), vb.len());
            for (ua, ub) in va.iter().zip(vb) {
                assert_eq!(ua.map(f32::to_bits), ub.map(f32::to_bits));
            }
        }
        assert_eq!(
            a.game_attributes.colors.len(),
            b.game_attributes.colors.len()
        );
        for ((ka, va), (kb, vb)) in a
            .game_attributes
            .colors
            .iter()
            .zip(&b.game_attributes.colors)
        {
            assert_eq!(ka, kb);
            assert_eq!(va.len(), vb.len());
            for (ca, cb) in va.iter().zip(vb) {
                assert_eq!(ca.map(f32::to_bits), cb.map(f32::to_bits));
            }
        }
    }

    fn rich_test_mesh() -> PolyMesh {
        let mut vertices = BTreeMap::new();
        vertices.insert(VertexId(1), [-0.0, 0.0, 1.25]);
        vertices.insert(VertexId(2), [4.0, -0.0, 1.25]);
        vertices.insert(VertexId(3), [4.0, 4.0, 1.25]);
        vertices.insert(VertexId(4), [0.0, 4.0, 1.25]);
        vertices.insert(VertexId(5), [1.0, 1.0, 1.25]);
        vertices.insert(VertexId(6), [1.0, 3.0, 1.25]);
        vertices.insert(VertexId(7), [3.0, 3.0, 1.25]);
        vertices.insert(VertexId(8), [3.0, 1.0, 1.25]);
        vertices.insert(VertexId(9), [0.0, 0.0, 0.0]);
        vertices.insert(VertexId(10), [4.0, 0.0, 0.0]);

        let mut faces = BTreeMap::new();
        faces.insert(
            FaceId(20),
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Flat,
                vertices: vec![
                    VertexId(1),
                    VertexId(2),
                    VertexId(3),
                    VertexId(4),
                    VertexId(5),
                    VertexId(6),
                    VertexId(7),
                    VertexId(8),
                ],
                corner_uvs: vec![
                    [-0.0, 0.0],
                    [1.0, 0.0],
                    [1.0, 1.0],
                    [0.0, 1.0],
                    [0.25, 0.25],
                    [0.25, 0.75],
                    [0.75, 0.75],
                    [0.75, 0.25],
                ],
                material: 7,
                hole_starts: vec![4],
                hole_names: vec!["opening_1".into()],
            },
        );
        faces.insert(
            FaceId(21),
            PolyFace {
                quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                shading: FaceShading::Smooth,
                vertices: vec![VertexId(1), VertexId(2), VertexId(10), VertexId(9)],
                corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.5], [0.0, 0.5]],
                material: 3,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        faces.insert(
            FaceId(22),
            PolyFace {
                quad_diagonal: Some(QuadDiagonal::OneThree),
                shading: FaceShading::Smooth,
                vertices: vec![VertexId(2), VertexId(3), VertexId(10), VertexId(9)],
                corner_uvs: vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );

        let mut edges = BTreeMap::new();
        edges.insert(
            EdgeId(30),
            PolyEdge {
                vertices: [VertexId(1), VertexId(2)],
                seam: true,
                crease: 0.75,
            },
        );
        edges.insert(
            EdgeId(31),
            PolyEdge {
                vertices: [VertexId(2), VertexId(3)],
                seam: false,
                crease: -0.0,
            },
        );

        let mut uv1 = BTreeMap::new();
        uv1.insert(
            FaceId(21),
            vec![[0.125, -0.0], [0.875, 0.0], [0.875, 0.5], [0.125, 0.5]],
        );
        let mut colors = BTreeMap::new();
        colors.insert(
            FaceId(21),
            vec![
                [1.0, 0.5, 0.25, 1.0],
                [0.0, 0.25, 0.5, 0.75],
                [0.25, 0.5, 0.75, 1.0],
                [-0.0, 0.0, 1.0, 0.5],
            ],
        );

        PolyMesh {
            game_attributes: game::Attributes { colors, uv1 },
            vertices,
            faces,
            edges,
            next_id: 99,
        }
    }

    #[test]
    fn bit_exact_roundtrip_all_fields_and_multiple_sequential_meshes() {
        let empty = PolyMesh::default();
        let rich = rich_test_mesh();
        let mut buf = Vec::new();
        encode_poly_mesh(&empty, &mut buf).unwrap();
        encode_poly_mesh(&rich, &mut buf).unwrap();
        let trailing = b"TRAILER";
        buf.extend_from_slice(trailing);

        let mut cursor = 0;
        let decoded_empty = decode_poly_mesh(&buf, &mut cursor).unwrap();
        let decoded_rich = decode_poly_mesh(&buf, &mut cursor).unwrap();
        assert_eq!(&buf[cursor..], trailing);
        assert_bit_exact_mesh(&empty, &decoded_empty);
        assert_bit_exact_mesh(&rich, &decoded_rich);
    }

    #[test]
    fn rejects_every_prefix_truncation() {
        let rich = rich_test_mesh();
        let mut buf = Vec::new();
        encode_poly_mesh(&rich, &mut buf).unwrap();
        for truncated_len in 0..buf.len() {
            let mut cursor = 0;
            assert!(
                decode_poly_mesh(&buf[..truncated_len], &mut cursor).is_err(),
                "expected truncation error at length {truncated_len}/{}",
                buf.len()
            );
        }
    }

    #[test]
    fn rejects_non_finite_coordinates_uvs_creases_and_attributes() {
        let rich = rich_test_mesh();
        let mut base = Vec::new();
        encode_poly_mesh(&rich, &mut base).unwrap();

        // Vertex 1 x coordinate sits right after next_id (8) + v_count (4) + v_id (8) = offset 20.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut corrupted = base.clone();
            corrupted[20..24].copy_from_slice(&bad.to_bits().to_le_bytes());
            let mut cursor = 0;
            assert!(decode_poly_mesh(&corrupted, &mut cursor).is_err());
        }

        // Encoding rejects non-finite coordinates and rolls back `out`.
        let mut bad_mesh = rich.clone();
        bad_mesh.vertices.insert(VertexId(1), [f32::NAN, 0.0, 0.0]);
        let mut out = vec![0xAA, 0xBB];
        assert!(encode_poly_mesh(&bad_mesh, &mut out).is_err());
        assert_eq!(out, vec![0xAA, 0xBB]);

        // Non-finite UV, crease, uv1, and color are also rejected on encode.
        let mut bad_uv = rich.clone();
        bad_uv.faces.get_mut(&FaceId(21)).unwrap().corner_uvs[0][1] = f32::INFINITY;
        assert!(encode_poly_mesh(&bad_uv, &mut Vec::new()).is_err());

        let mut bad_crease = rich.clone();
        bad_crease.edges.get_mut(&EdgeId(30)).unwrap().crease = f32::NEG_INFINITY;
        assert!(encode_poly_mesh(&bad_crease, &mut Vec::new()).is_err());

        let mut bad_uv1 = rich.clone();
        bad_uv1.game_attributes.uv1.get_mut(&FaceId(21)).unwrap()[0][0] = f32::NAN;
        assert!(encode_poly_mesh(&bad_uv1, &mut Vec::new()).is_err());

        let mut bad_color = rich.clone();
        bad_color
            .game_attributes
            .colors
            .get_mut(&FaceId(21))
            .unwrap()[0][3] = f32::INFINITY;
        assert!(encode_poly_mesh(&bad_color, &mut Vec::new()).is_err());
    }

    #[test]
    fn rejects_corrupted_tags_unsorted_ids_and_oom_counts() {
        // Huge vertex count in tiny buffer must fail immediately without OOM.
        let mut oom_buf = Vec::new();
        oom_buf.extend_from_slice(&1u64.to_le_bytes());
        oom_buf.extend_from_slice(&u32::MAX.to_le_bytes());
        let mut cursor = 0;
        assert!(decode_poly_mesh(&oom_buf, &mut cursor).is_err());

        // Count below MAX_VERTICES but exceeding remaining bytes must also fail immediately.
        let mut truncated_count = Vec::new();
        truncated_count.extend_from_slice(&1u64.to_le_bytes());
        truncated_count.extend_from_slice(&(MAX_VERTICES as u32).to_le_bytes());
        let mut cursor = 0;
        assert!(decode_poly_mesh(&truncated_count, &mut cursor).is_err());

        // Duplicate / unsorted vertex IDs must be rejected.
        let mut dup_ids = Vec::new();
        dup_ids.extend_from_slice(&10u64.to_le_bytes());
        dup_ids.extend_from_slice(&2u32.to_le_bytes());
        for _ in 0..2 {
            dup_ids.extend_from_slice(&5u64.to_le_bytes());
            dup_ids.extend_from_slice(&[0u8; 12]);
        }
        dup_ids.extend_from_slice(&[0u8; 16]); // 0 faces, edges, uv1, colors
        let mut cursor = 0;
        assert!(decode_poly_mesh(&dup_ids, &mut cursor).is_err());

        // Invalid shading / quad_diagonal / seam tags must be rejected.
        let mut buf = Vec::new();
        encode_poly_mesh(&rich_test_mesh(), &mut buf).unwrap();
        // Offset to Face 20: next_id(8) + v_count(4) + 10*20(200) + f_count(4) + face_id(8) + material(4) = 228
        let shading_offset = 8 + 4 + 10 * VERTEX_BYTES + 4 + 8 + 4;
        let mut bad_shading = buf.clone();
        bad_shading[shading_offset] = 2;
        assert!(decode_poly_mesh(&bad_shading, &mut 0).is_err());

        let mut bad_diag = buf.clone();
        bad_diag[shading_offset + 1] = 3;
        assert!(decode_poly_mesh(&bad_diag, &mut 0).is_err());

        // Out-of-bounds initial cursor must fail cleanly.
        let mut oob_cursor = buf.len() + 1;
        assert!(decode_poly_mesh(&buf, &mut oob_cursor).is_err());
    }
}
