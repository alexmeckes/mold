//! Zero-DOM byte-exact streaming JSON serialization compatible with `serde_json::Value`.
use mesh_model::{
    EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, PolyMesh, QuadDiagonal, Triangulation,
    VertexId, game, precise::PreciseMeshV1,
};
use std::{cmp::Ordering, collections::BTreeMap, io};

const POW10: [u64; 20] = [
    1,
    10,
    100,
    1_000,
    10_000,
    100_000,
    1_000_000,
    10_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
    100_000_000_000,
    1_000_000_000_000,
    10_000_000_000_000,
    100_000_000_000_000,
    1_000_000_000_000_000,
    10_000_000_000_000_000,
    100_000_000_000_000_000,
    1_000_000_000_000_000_000,
    10_000_000_000_000_000_000,
];

const DIGITS2: &[u8; 200] = b"\
0001020304050607080910111213141516171819\
2021222324252627282930313233343536373839\
4041424344454647484950515253545556575859\
6061626364656667686970717273747576777879\
8081828384858687888990919293949596979899";

/// Compare two `u64` values in canonical unsigned decimal lexicographic order without allocation.
#[inline]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn cmp_u64_decimal_lex(a: u64, b: u64) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let da = a.checked_ilog10().unwrap_or(0) as usize;
    let db = b.checked_ilog10().unwrap_or(0) as usize;
    match da.cmp(&db) {
        Ordering::Equal => a.cmp(&b),
        Ordering::Less => {
            let prefix = b / POW10[db - da];
            if a <= prefix {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
        Ordering::Greater => {
            let prefix = a / POW10[da - db];
            if prefix < b {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
    }
}

#[inline]
fn digit_count_u64(v: u64) -> usize {
    if v < 10 {
        1
    } else if v < 100 {
        2
    } else if v < 1_000 {
        3
    } else if v < 10_000 {
        4
    } else if v < 100_000 {
        5
    } else if v < 1_000_000 {
        6
    } else {
        1 + POW10[1..].partition_point(|&p| p <= v)
    }
}

#[inline]
fn push_u64(buf: &mut Vec<u8>, mut v: u64) {
    if v < 10 {
        buf.push(b'0' + v as u8);
        return;
    }
    if v < 100 {
        let idx = (v as usize) * 2;
        buf.push(DIGITS2[idx]);
        buf.push(DIGITS2[idx + 1]);
        return;
    }
    let mut tmp = [0u8; 20];
    let mut pos = 20usize;
    while v >= 100 {
        let rem = (v % 100) as usize * 2;
        v /= 100;
        pos -= 2;
        tmp[pos] = DIGITS2[rem];
        tmp[pos + 1] = DIGITS2[rem + 1];
    }
    if v >= 10 {
        let rem = (v as usize) * 2;
        pos -= 2;
        tmp[pos] = DIGITS2[rem];
        tmp[pos + 1] = DIGITS2[rem + 1];
    } else {
        pos -= 1;
        tmp[pos] = b'0' + v as u8;
    }
    buf.extend_from_slice(&tmp[pos..]);
}

#[inline]
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    push_u64(buf, u64::from(v));
}

#[inline]
#[allow(dead_code)]
fn push_usize(buf: &mut Vec<u8>, v: usize) {
    push_u64(buf, v as u64);
}

#[inline]
#[allow(dead_code)]
fn push_i64(buf: &mut Vec<u8>, v: i64) {
    if v < 0 {
        buf.push(b'-');
    }
    push_u64(buf, v.unsigned_abs());
}

#[inline]
fn push_f32_as_f64(buf: &mut Vec<u8>, v: f32) {
    const BITS_POS_ZERO: u32 = 0.0_f32.to_bits();
    const BITS_NEG_ZERO: u32 = (-0.0_f32).to_bits();
    const BITS_POS_ONE: u32 = 1.0_f32.to_bits();
    const BITS_NEG_ONE: u32 = (-1.0_f32).to_bits();
    const BITS_POS_HALF: u32 = 0.5_f32.to_bits();
    const BITS_NEG_HALF: u32 = (-0.5_f32).to_bits();
    const BITS_QUARTER: u32 = 0.25_f32.to_bits();
    const BITS_THREE_QUARTERS: u32 = 0.75_f32.to_bits();

    match v.to_bits() {
        BITS_POS_ZERO => buf.extend_from_slice(b"0.0"),
        BITS_NEG_ZERO => buf.extend_from_slice(b"-0.0"),
        BITS_POS_ONE => buf.extend_from_slice(b"1.0"),
        BITS_NEG_ONE => buf.extend_from_slice(b"-1.0"),
        BITS_POS_HALF => buf.extend_from_slice(b"0.5"),
        BITS_NEG_HALF => buf.extend_from_slice(b"-0.5"),
        BITS_QUARTER => buf.extend_from_slice(b"0.25"),
        BITS_THREE_QUARTERS => buf.extend_from_slice(b"0.75"),
        _ if !v.is_finite() => buf.extend_from_slice(b"null"),
        _ => {
            let _ = serde_json::ser::Formatter::write_f64(
                &mut serde_json::ser::CompactFormatter,
                buf,
                f64::from(v),
            );
        }
    }
}

#[inline]
fn push_f64(buf: &mut Vec<u8>, v: f64) {
    const BITS_POS_ZERO: u64 = 0.0_f64.to_bits();
    const BITS_NEG_ZERO: u64 = (-0.0_f64).to_bits();
    const BITS_POS_ONE: u64 = 1.0_f64.to_bits();
    const BITS_NEG_ONE: u64 = (-1.0_f64).to_bits();
    const BITS_POS_HALF: u64 = 0.5_f64.to_bits();
    const BITS_NEG_HALF: u64 = (-0.5_f64).to_bits();
    const BITS_QUARTER: u64 = 0.25_f64.to_bits();
    const BITS_THREE_QUARTERS: u64 = 0.75_f64.to_bits();

    match v.to_bits() {
        BITS_POS_ZERO => buf.extend_from_slice(b"0.0"),
        BITS_NEG_ZERO => buf.extend_from_slice(b"-0.0"),
        BITS_POS_ONE => buf.extend_from_slice(b"1.0"),
        BITS_NEG_ONE => buf.extend_from_slice(b"-1.0"),
        BITS_POS_HALF => buf.extend_from_slice(b"0.5"),
        BITS_NEG_HALF => buf.extend_from_slice(b"-0.5"),
        BITS_QUARTER => buf.extend_from_slice(b"0.25"),
        BITS_THREE_QUARTERS => buf.extend_from_slice(b"0.75"),
        _ if !v.is_finite() => buf.extend_from_slice(b"null"),
        _ => {
            let _ = serde_json::ser::Formatter::write_f64(
                &mut serde_json::ser::CompactFormatter,
                buf,
                v,
            );
        }
    }
}

#[inline]
fn push_escaped_str(buf: &mut Vec<u8>, s: &str) -> crate::Result<()> {
    serde_json::to_writer(&mut *buf, s)?;
    Ok(())
}

trait IdKey: Copy + Ord {
    fn as_u64(self) -> u64;
}
impl IdKey for VertexId {
    #[inline]
    fn as_u64(self) -> u64 {
        self.0
    }
}
impl IdKey for FaceId {
    #[inline]
    fn as_u64(self) -> u64 {
        self.0
    }
}
impl IdKey for EdgeId {
    #[inline]
    fn as_u64(self) -> u64 {
        self.0
    }
}

/// Emit a `BTreeMap<IdKey, V>` as a JSON object in canonical decimal-lexicographic key order
/// using an O(N) K-way merge over the `<= 20` contiguous digit-count runs (zero divisions).
fn write_id_map<K, V, F>(
    buf: &mut Vec<u8>,
    map: &BTreeMap<K, V>,
    mut write_val: F,
) -> crate::Result<()>
where
    K: IdKey,
    F: FnMut(&mut Vec<u8>, &V) -> crate::Result<()>,
{
    buf.push(b'{');
    if map.is_empty() {
        buf.push(b'}');
        return Ok(());
    }
    let first_id = map.first_key_value().unwrap().0.as_u64();
    let last_id = map.last_key_value().unwrap().0.as_u64();
    let first_digits = digit_count_u64(first_id);
    let last_digits = digit_count_u64(last_id);
    if first_digits == last_digits {
        let mut first = true;
        for (k, v) in map {
            if !first {
                buf.push(b',');
            }
            first = false;
            buf.push(b'"');
            push_u64(buf, k.as_u64());
            buf.extend_from_slice(b"\":");
            write_val(buf, v)?;
        }
        buf.push(b'}');
        return Ok(());
    }

    struct Run {
        pos: usize,
        end: usize,
        scale: u128,
        digits: u128,
        sort_key: u128,
    }

    let mut entries: Vec<(u64, &V)> = Vec::with_capacity(map.len());
    let mut runs: Vec<Run> = Vec::with_capacity(last_digits - first_digits + 1);
    let mut cur_digits = first_digits;
    let mut cur_limit = if cur_digits < 20 {
        POW10[cur_digits]
    } else {
        u64::MAX
    };
    let mut run_start = 0usize;

    for (k, v) in map {
        let id = k.as_u64();
        if cur_digits < 20 && id >= cur_limit {
            let end = entries.len();
            if end > run_start {
                let scale = u128::from(POW10[20 - cur_digits]);
                let d = cur_digits as u128;
                let sort_key = ((u128::from(entries[run_start].0) * scale) << 5) | d;
                runs.push(Run {
                    pos: run_start,
                    end,
                    scale,
                    digits: d,
                    sort_key,
                });
            }
            run_start = end;
            cur_digits = digit_count_u64(id);
            cur_limit = if cur_digits < 20 {
                POW10[cur_digits]
            } else {
                u64::MAX
            };
        }
        entries.push((id, v));
    }
    if entries.len() > run_start {
        let scale = u128::from(POW10[20 - cur_digits]);
        let d = cur_digits as u128;
        let sort_key = ((u128::from(entries[run_start].0) * scale) << 5) | d;
        runs.push(Run {
            pos: run_start,
            end: entries.len(),
            scale,
            digits: d,
            sort_key,
        });
    }

    let mut first = true;
    while runs.len() > 1 {
        let mut best = 0usize;
        let mut best_key = runs[0].sort_key;
        for (i, run) in runs.iter().enumerate().skip(1) {
            if run.sort_key < best_key {
                best_key = run.sort_key;
                best = i;
            }
        }
        let (id, v) = entries[runs[best].pos];
        if !first {
            buf.push(b',');
        }
        first = false;
        buf.push(b'"');
        push_u64(buf, id);
        buf.extend_from_slice(b"\":");
        write_val(buf, v)?;

        let run = &mut runs[best];
        run.pos += 1;
        if run.pos < run.end {
            run.sort_key = ((u128::from(entries[run.pos].0) * run.scale) << 5) | run.digits;
        } else {
            runs.swap_remove(best);
        }
    }
    if let Some(last_run) = runs.first() {
        for &(id, v) in &entries[last_run.pos..last_run.end] {
            if !first {
                buf.push(b',');
            }
            first = false;
            buf.push(b'"');
            push_u64(buf, id);
            buf.extend_from_slice(b"\":");
            write_val(buf, v)?;
        }
    }
    buf.push(b'}');
    Ok(())
}

#[inline]
fn write_f32_vec2(buf: &mut Vec<u8>, v: &[f32; 2]) {
    buf.push(b'[');
    push_f32_as_f64(buf, v[0]);
    buf.push(b',');
    push_f32_as_f64(buf, v[1]);
    buf.push(b']');
}

#[inline]
fn write_f32_vec3(buf: &mut Vec<u8>, v: &[f32; 3]) {
    buf.push(b'[');
    push_f32_as_f64(buf, v[0]);
    buf.push(b',');
    push_f32_as_f64(buf, v[1]);
    buf.push(b',');
    push_f32_as_f64(buf, v[2]);
    buf.push(b']');
}

#[inline]
fn write_f32_vec4(buf: &mut Vec<u8>, v: &[f32; 4]) {
    buf.push(b'[');
    push_f32_as_f64(buf, v[0]);
    buf.push(b',');
    push_f32_as_f64(buf, v[1]);
    buf.push(b',');
    push_f32_as_f64(buf, v[2]);
    buf.push(b',');
    push_f32_as_f64(buf, v[3]);
    buf.push(b']');
}

#[inline]
fn write_f64_vec3(buf: &mut Vec<u8>, v: &[f64; 3]) {
    buf.push(b'[');
    push_f64(buf, v[0]);
    buf.push(b',');
    push_f64(buf, v[1]);
    buf.push(b',');
    push_f64(buf, v[2]);
    buf.push(b']');
}

fn write_poly_edge(buf: &mut Vec<u8>, edge: &PolyEdge) -> crate::Result<()> {
    let PolyEdge {
        vertices,
        seam,
        crease,
    } = edge;
    buf.extend_from_slice(b"{\"crease\":");
    push_f32_as_f64(buf, *crease);
    if *seam {
        buf.extend_from_slice(b",\"seam\":true,\"vertices\":[");
    } else {
        buf.extend_from_slice(b",\"seam\":false,\"vertices\":[");
    }
    push_u64(buf, vertices[0].0);
    buf.push(b',');
    push_u64(buf, vertices[1].0);
    buf.extend_from_slice(b"]}");
    Ok(())
}

fn write_poly_face(buf: &mut Vec<u8>, face: &PolyFace) -> crate::Result<()> {
    let PolyFace {
        quad_diagonal,
        shading,
        vertices,
        corner_uvs,
        material,
        hole_starts,
        hole_names,
    } = face;
    buf.extend_from_slice(b"{\"corner_uvs\":[");
    for (i, uv) in corner_uvs.iter().enumerate() {
        if i > 0 {
            buf.push(b',');
        }
        write_f32_vec2(buf, uv);
    }
    buf.push(b']');
    if !hole_names.is_empty() {
        buf.extend_from_slice(b",\"hole_names\":[");
        for (i, name) in hole_names.iter().enumerate() {
            if i > 0 {
                buf.push(b',');
            }
            push_escaped_str(buf, name)?;
        }
        buf.push(b']');
    }
    if !hole_starts.is_empty() {
        buf.extend_from_slice(b",\"hole_starts\":[");
        for (i, &start) in hole_starts.iter().enumerate() {
            if i > 0 {
                buf.push(b',');
            }
            push_u32(buf, start);
        }
        buf.push(b']');
    }
    buf.extend_from_slice(b",\"material\":");
    push_u32(buf, *material);
    if let Some(diag) = quad_diagonal {
        match diag {
            QuadDiagonal::ZeroTwo => buf.extend_from_slice(b",\"quad_diagonal\":\"zero_two\""),
            QuadDiagonal::OneThree => buf.extend_from_slice(b",\"quad_diagonal\":\"one_three\""),
        }
    }
    if !shading.is_flat() {
        match shading {
            FaceShading::Flat => {}
            FaceShading::Smooth => buf.extend_from_slice(b",\"shading\":\"smooth\""),
        }
    }
    buf.extend_from_slice(b",\"vertices\":[");
    for (i, &vid) in vertices.iter().enumerate() {
        if i > 0 {
            buf.push(b',');
        }
        push_u64(buf, vid.0);
    }
    buf.extend_from_slice(b"]}");
    Ok(())
}

fn write_game_attributes(buf: &mut Vec<u8>, attrs: &game::Attributes) -> crate::Result<()> {
    let game::Attributes { colors, uv1 } = attrs;
    buf.push(b'{');
    let mut wrote_any = false;
    if !colors.is_empty() {
        buf.extend_from_slice(b"\"colors\":");
        write_id_map(buf, colors, |buf, vals| {
            buf.push(b'[');
            for (i, c) in vals.iter().enumerate() {
                if i > 0 {
                    buf.push(b',');
                }
                write_f32_vec4(buf, c);
            }
            buf.push(b']');
            Ok(())
        })?;
        wrote_any = true;
    }
    if !uv1.is_empty() {
        if wrote_any {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"uv1\":");
        write_id_map(buf, uv1, |buf, vals| {
            buf.push(b'[');
            for (i, uv) in vals.iter().enumerate() {
                if i > 0 {
                    buf.push(b',');
                }
                write_f32_vec2(buf, uv);
            }
            buf.push(b']');
            Ok(())
        })?;
    }
    buf.push(b'}');
    Ok(())
}

fn write_poly_mesh(buf: &mut Vec<u8>, mesh: &PolyMesh) -> crate::Result<()> {
    let PolyMesh {
        game_attributes,
        vertices,
        faces,
        edges,
        next_id,
    } = mesh;
    buf.extend_from_slice(b"{\"edges\":");
    write_id_map(buf, edges, write_poly_edge)?;
    buf.extend_from_slice(b",\"faces\":");
    write_id_map(buf, faces, write_poly_face)?;
    if !game_attributes.is_empty() {
        buf.extend_from_slice(b",\"game_attributes\":");
        write_game_attributes(buf, game_attributes)?;
    }
    buf.extend_from_slice(b",\"next_id\":");
    push_u64(buf, *next_id);
    buf.extend_from_slice(b",\"vertices\":");
    write_id_map(buf, vertices, |buf, pos| {
        write_f32_vec3(buf, pos);
        Ok(())
    })?;
    buf.push(b'}');
    Ok(())
}

fn write_precise_mesh(buf: &mut Vec<u8>, mesh: &PreciseMeshV1) -> crate::Result<()> {
    let PreciseMeshV1 {
        game_attributes,
        vertices,
        faces,
        edges,
        next_id,
    } = mesh;
    buf.extend_from_slice(b"{\"edges\":");
    write_id_map(buf, edges, write_poly_edge)?;
    buf.extend_from_slice(b",\"faces\":");
    write_id_map(buf, faces, write_poly_face)?;
    if !game_attributes.is_empty() {
        buf.extend_from_slice(b",\"game_attributes\":");
        write_game_attributes(buf, game_attributes)?;
    }
    buf.extend_from_slice(b",\"next_id\":");
    push_u64(buf, *next_id);
    buf.extend_from_slice(b",\"vertices\":");
    write_id_map(buf, vertices, |buf, pos| {
        write_f64_vec3(buf, pos);
        Ok(())
    })?;
    buf.push(b'}');
    Ok(())
}

fn write_part_triangulation(buf: &mut Vec<u8>, tri: &Triangulation) {
    buf.extend_from_slice(b"{\"positions\":[");
    for (i, pos) in tri.mesh.positions.iter().enumerate() {
        if i > 0 {
            buf.push(b',');
        }
        write_f32_vec3(buf, pos);
    }
    buf.extend_from_slice(b"],\"triangle_faces\":[");
    for (i, &fid) in tri.triangle_faces.iter().enumerate() {
        if i > 0 {
            buf.push(b',');
        }
        push_u64(buf, fid.0);
    }
    buf.extend_from_slice(b"],\"triangles\":[");
    for (i, &[a, b, c]) in tri.mesh.triangles.iter().enumerate() {
        if i > 0 {
            buf.push(b',');
        }
        buf.push(b'[');
        push_u32(buf, a);
        buf.push(b',');
        push_u32(buf, b);
        buf.push(b',');
        push_u32(buf, c);
        buf.push(b']');
    }
    buf.extend_from_slice(b"]}");
}

fn estimate_mesh_bytes(verts: usize, edges: usize, faces: usize) -> usize {
    256 + verts * 48 + edges * 64 + faces * 192
}

pub(crate) fn write_get_mesh_response(
    out: &mut impl io::Write,
    mesh: &PolyMesh,
) -> crate::Result<()> {
    let mut buf = Vec::with_capacity(estimate_mesh_bytes(
        mesh.vertices.len(),
        mesh.edges.len(),
        mesh.faces.len(),
    ));
    buf.extend_from_slice(b"{\"ok\":true,\"result\":{\"mesh\":");
    write_poly_mesh(&mut buf, mesh)?;
    buf.extend_from_slice(b"}}\n");
    out.write_all(&buf)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_asset_get_mesh_response(
    out: &mut impl io::Write,
    asset_id: &str,
    revision: u64,
    part: &str,
    document_id: &str,
    part_revision: u64,
    mesh: &PolyMesh,
    triangulation: &Triangulation,
) -> crate::Result<()> {
    let cap = estimate_mesh_bytes(mesh.vertices.len(), mesh.edges.len(), mesh.faces.len())
        + triangulation.mesh.positions.len() * 40
        + triangulation.mesh.triangles.len() * 28
        + asset_id.len()
        + document_id.len()
        + part.len()
        + 256;
    let mut buf = Vec::with_capacity(cap);
    buf.extend_from_slice(b"{\"ok\":true,\"result\":{\"asset_id\":");
    push_escaped_str(&mut buf, asset_id)?;
    buf.extend_from_slice(b",\"document_id\":");
    push_escaped_str(&mut buf, document_id)?;
    buf.extend_from_slice(b",\"mesh\":");
    write_poly_mesh(&mut buf, mesh)?;
    buf.extend_from_slice(b",\"part\":");
    push_escaped_str(&mut buf, part)?;
    buf.extend_from_slice(b",\"part_revision\":");
    push_u64(&mut buf, part_revision);
    buf.extend_from_slice(b",\"revision\":");
    push_u64(&mut buf, revision);
    buf.extend_from_slice(b",\"triangulation\":");
    write_part_triangulation(&mut buf, triangulation);
    buf.extend_from_slice(b"}}\n");
    out.write_all(&buf)?;
    Ok(())
}

pub(crate) fn write_precise_get_mesh_response(
    out: &mut impl io::Write,
    mesh: &PreciseMeshV1,
    revision: u64,
) -> crate::Result<()> {
    let mut buf = Vec::with_capacity(
        estimate_mesh_bytes(mesh.vertices.len(), mesh.edges.len(), mesh.faces.len())
            + mesh.vertices.len() * 24,
    );
    buf.extend_from_slice(
        b"{\"ok\":true,\"result\":{\"geometry\":\"precise_polygon_mesh_v1\",\"mesh\":",
    );
    write_precise_mesh(&mut buf, mesh)?;
    buf.extend_from_slice(b",\"revision\":");
    push_u64(&mut buf, revision);
    buf.extend_from_slice(b"}}\n");
    out.write_all(&buf)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol;
    use serde_json::json;

    #[test]
    fn cmp_u64_decimal_lex_matches_string_order() {
        let samples = [
            0u64,
            1,
            2,
            3,
            9,
            10,
            11,
            19,
            20,
            99,
            100,
            101,
            109,
            110,
            199,
            200,
            999,
            1_000,
            1_001,
            9_999,
            10_000,
            9_007_199_254_740_992,
            9_007_199_254_740_993,
            10_000_000_000_000_000_000,
            u64::MAX - 1,
            u64::MAX,
        ];
        for &a in &samples {
            let sa = a.to_string();
            for &b in &samples {
                let sb = b.to_string();
                assert_eq!(
                    cmp_u64_decimal_lex(a, b),
                    sa.cmp(&sb),
                    "mismatch for a={a}, b={b}"
                );
            }
        }
    }

    #[test]
    fn kway_merge_id_map_and_fast_primitives_match_serde_json() {
        let samples = [
            0u64,
            1,
            2,
            9,
            10,
            11,
            19,
            20,
            99,
            100,
            101,
            110,
            199,
            999,
            1_000,
            9_999,
            10_000,
            999_999,
            1_000_000,
            9_007_199_254_740_993,
            9_999_999_999_999_999_999,
            10_000_000_000_000_000_000,
            u64::MAX - 1,
            u64::MAX,
        ];
        let mut map = BTreeMap::new();
        for &id in &samples {
            map.insert(VertexId(id), id);
        }
        let mut buf = Vec::new();
        write_id_map(&mut buf, &map, |b, &v| {
            push_u64(b, v);
            Ok(())
        })
        .unwrap();
        let expected = serde_json::to_vec(&json!(map)).unwrap();
        assert_eq!(buf, expected);

        for &v in &[0i64, -1, 1, -42, 42, i64::MIN, i64::MAX] {
            let mut b = Vec::new();
            push_i64(&mut b, v);
            assert_eq!(b, v.to_string().as_bytes());
        }
        for &f in &[
            0.0_f32, -0.0, 1.0, -1.0, 0.5, -0.5, 0.25, 0.75, 0.1, -3.5, 1e-7, 1e20,
        ] {
            let mut b = Vec::new();
            push_f32_as_f64(&mut b, f);
            let exp = serde_json::to_vec(&json!(f)).unwrap();
            assert_eq!(b, exp, "f32 mismatch for {f:?}");
        }
    }

    fn build_rich_mesh() -> PolyMesh {
        let mut mesh = PolyMesh {
            next_id: u64::MAX,
            ..PolyMesh::default()
        };
        let vids = [
            VertexId(1),
            VertexId(2),
            VertexId(10),
            VertexId(11),
            VertexId(100),
            VertexId(9_007_199_254_740_993),
        ];
        let coords = [
            [0.1_f32, -0.0_f32, 0.3_f32],
            [1.2_f32, 2.3_f32, -0.0_f32],
            [10.0_f32, 0.1_f32, 1.000_001_f32],
            [-0.5_f32, 0.25_f32, 0.125_f32],
            [std::f32::consts::PI, -std::f32::consts::E, 0.0_f32],
            [0.000_1_f32, 999.9_f32, -0.0_f32],
        ];
        for (vid, p) in vids.into_iter().zip(coords) {
            mesh.vertices.insert(vid, p);
        }

        // Face 2: flat face with holes, hole_names, no quad_diagonal
        mesh.faces.insert(
            FaceId(2),
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Flat,
                vertices: vec![
                    VertexId(1),
                    VertexId(2),
                    VertexId(10),
                    VertexId(11),
                    VertexId(100),
                    VertexId(9_007_199_254_740_993),
                ],
                corner_uvs: vec![
                    [0.1_f32, -0.0_f32],
                    [1.0, 0.0],
                    [1.0, 1.0],
                    [0.2, 0.2],
                    [0.3, 0.2],
                    [0.2, 0.3],
                ],
                material: 3,
                hole_starts: vec![3],
                hole_names: vec!["bore_01".into()],
            },
        );
        // Face 10: smooth quad with ZeroTwo diagonal
        mesh.faces.insert(
            FaceId(10),
            PolyFace {
                quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                shading: FaceShading::Smooth,
                vertices: vec![VertexId(1), VertexId(2), VertexId(10), VertexId(11)],
                corner_uvs: vec![[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [-0.0, 0.1]],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        // Face 100: flat quad with OneThree diagonal
        mesh.faces.insert(
            FaceId(100),
            PolyFace {
                quad_diagonal: Some(QuadDiagonal::OneThree),
                shading: FaceShading::Flat,
                vertices: vec![VertexId(2), VertexId(10), VertexId(11), VertexId(100)],
                corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                material: 7,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );

        mesh.edges.insert(
            EdgeId(1),
            PolyEdge {
                vertices: [VertexId(1), VertexId(2)],
                seam: true,
                crease: 0.1_f32,
            },
        );
        mesh.edges.insert(
            EdgeId(10),
            PolyEdge {
                vertices: [VertexId(2), VertexId(10)],
                seam: false,
                crease: -0.0_f32,
            },
        );
        mesh.edges.insert(
            EdgeId(2),
            PolyEdge {
                vertices: [VertexId(10), VertexId(11)],
                seam: true,
                crease: 0.75_f32,
            },
        );

        mesh.game_attributes.uv1.insert(
            FaceId(2),
            vec![
                [0.1_f32, 0.2_f32],
                [0.3, 0.4],
                [0.5, 0.6],
                [0.7, 0.8],
                [0.9, -0.0],
                [0.15, 0.25],
            ],
        );
        mesh.game_attributes
            .uv1
            .insert(FaceId(100), vec![[0.1, 0.2]; 4]);
        mesh.game_attributes
            .colors
            .insert(FaceId(10), vec![[0.1_f32, 0.2_f32, 0.3_f32, 1.0_f32]; 4]);
        mesh.game_attributes
            .colors
            .insert(FaceId(2), vec![[0.9_f32, -0.0_f32, 0.5_f32, 1.0_f32]; 6]);

        mesh
    }

    #[test]
    fn stream_get_mesh_is_byte_exact_with_value_path() {
        for mesh in [PolyMesh::default(), build_rich_mesh()] {
            let mut expected =
                serde_json::to_vec(&protocol::success_response(json!({"mesh": &mesh}))).unwrap();
            expected.push(b'\n');

            let mut streamed = Vec::new();
            write_get_mesh_response(&mut streamed, &mesh).unwrap();
            assert_eq!(streamed, expected);
        }
    }

    #[test]
    fn stream_asset_get_mesh_is_byte_exact_with_value_path() {
        let mesh = build_rich_mesh();
        let part = "part\"\\\nλ";
        let tri = Triangulation {
            mesh: mesh_core::Mesh {
                positions: vec![
                    [0.1_f32, -0.0_f32, 0.3_f32],
                    [1.2, 2.3, 3.4],
                    [4.5, 5.6, 6.7],
                ],
                triangles: vec![[0, 1, 2]],
                corner_uvs: vec![[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]],
            },
            vertex_ids: vec![VertexId(1), VertexId(2), VertexId(10)],
            triangle_faces: vec![FaceId(9_007_199_254_740_993)],
        };
        let legacy = json!({
            "asset_id": "asset-1",
            "revision": u64::MAX,
            "part": part,
            "document_id": "doc-1",
            "part_revision": 9_007_199_254_740_993_u64,
            "mesh": &mesh,
            "triangulation": {
                "positions": &tri.mesh.positions,
                "triangles": &tri.mesh.triangles,
                "triangle_faces": &tri.triangle_faces,
            }
        });
        let mut expected = serde_json::to_vec(&protocol::success_response(legacy)).unwrap();
        expected.push(b'\n');

        let mut streamed = Vec::new();
        write_asset_get_mesh_response(
            &mut streamed,
            "asset-1",
            u64::MAX,
            part,
            "doc-1",
            9_007_199_254_740_993,
            &mesh,
            &tri,
        )
        .unwrap();
        assert_eq!(streamed, expected);
    }

    #[test]
    fn stream_precise_get_mesh_is_byte_exact_with_value_path() {
        let rich = build_rich_mesh();
        let precise = PreciseMeshV1 {
            game_attributes: rich.game_attributes,
            vertices: rich
                .vertices
                .into_iter()
                .map(|(k, p)| {
                    (
                        k,
                        [f64::from(p[0]), f64::from(p[1]), f64::from(p[2]) + 1e-12],
                    )
                })
                .collect(),
            faces: rich.faces,
            edges: rich.edges,
            next_id: rich.next_id,
        };
        let rev = 42u64;
        let legacy = json!({
            "geometry": "precise_polygon_mesh_v1",
            "mesh": &precise,
            "revision": rev,
        });
        let mut expected = serde_json::to_vec(&protocol::success_response(legacy)).unwrap();
        expected.push(b'\n');

        let mut streamed = Vec::new();
        write_precise_get_mesh_response(&mut streamed, &precise, rev).unwrap();
        assert_eq!(streamed, expected);
    }
}
