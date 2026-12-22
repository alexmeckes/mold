//! Ephemeral proof reuse for one synchronous recovery operation. Only this
//! module's fixed represented-f32 intersection policy can populate or query it.
use super::{ContactTriangleIdentity, FaceId, PolyMesh, SpatialIndex};
use crate::{EdgeId, FaceShading, QuadDiagonal, VertexId};
use std::cell::RefCell;

const MAX_ENTRIES: usize = 64;
const MAX_KEY_BYTES: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
type Key = Vec<(FaceId, ContactTriangleIdentity)>;

#[derive(Clone, Copy)]
struct FlatFaceMeta {
    id: FaceId,
    quad_diagonal: Option<QuadDiagonal>,
    shading: FaceShading,
    material: u32,
    vert_len: u32,
    uv_len: u32,
    hole_starts_len: u32,
    hole_names_len: u32,
}

/// Compact flat snapshot of a validated `PolyMesh` requiring ~5 contiguous
/// allocations instead of thousands of per-face `Vec` / `BTreeMap` allocations.
/// Retains every bit needed for exact `contains_mesh` and `contains_geometry`.
struct FlatMeshSnapshot {
    full_hash: u64,
    geom_hash: u64,
    next_id: u64,
    vertices: Vec<(VertexId, [u32; 3])>,
    edges: Vec<(EdgeId, [VertexId; 2], bool, u32)>,
    faces_meta: Vec<FlatFaceMeta>,
    face_vertices: Vec<VertexId>,
    face_uvs: Vec<[u32; 2]>,
    face_hole_starts: Vec<u32>,
    face_hole_names: Vec<String>,
    colors_meta: Vec<(FaceId, u32)>,
    colors_data: Vec<[u32; 4]>,
    uv1_meta: Vec<(FaceId, u32)>,
    uv1_data: Vec<[u32; 2]>,
}

#[derive(Default)]
struct Cache {
    entries: Vec<(u64, Key)>,
    bytes: usize,
    mesh_entries: Vec<FlatMeshSnapshot>,
    mesh_bytes: usize,
}
#[inline]
fn mix_u64(hash: &mut u64, value: u64) {
    *hash = (hash.rotate_left(5) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
}
#[inline]
fn mix_u32(hash: &mut u64, value: u32) {
    mix_u64(hash, u64::from(value));
}
#[inline]
fn mix_u32_pair(hash: &mut u64, lo: u32, hi: u32) {
    mix_u64(hash, (u64::from(hi) << 32) | u64::from(lo));
}
#[inline]
fn mix_bytes(hash: &mut u64, mut bytes: &[u8]) {
    while bytes.len() >= 8 {
        let (chunk, rest) = bytes.split_at(8);
        mix_u64(hash, u64::from_le_bytes(chunk.try_into().unwrap()));
        bytes = rest;
    }
    if !bytes.is_empty() {
        let mut tail = 0u64;
        for (i, &b) in bytes.iter().enumerate() {
            tail |= u64::from(b) << (i * 8);
        }
        mix_u64(hash, tail ^ ((bytes.len() as u64) << 56));
    }
}
#[inline]
fn finish_hash(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
#[inline(always)]
fn canonical_f32_bits(x: f32) -> u32 {
    if x == 0.0 { 0 } else { x.to_bits() }
}
fn fingerprint(index: &SpatialIndex) -> u64 {
    let mut hash = 0x517c_c1b7_2722_0a95u64;
    mix_u64(&mut hash, index.triangles.len() as u64);
    for t in &index.triangles {
        mix_u64(&mut hash, t.face.0);
        for v in t.vertices {
            mix_u64(&mut hash, v.0);
        }
        for p in t.raw {
            mix_u32_pair(&mut hash, p[0].to_bits(), p[1].to_bits());
            mix_u32(&mut hash, p[2].to_bits());
        }
    }
    finish_hash(hash)
}
fn mesh_fingerprint(mesh: &PolyMesh) -> u64 {
    let mut hash = 0x517c_c1b7_2722_0a95u64;
    mix_u64(&mut hash, mesh.next_id);
    mix_u64(&mut hash, mesh.vertices.len() as u64);
    for (&vid, &p) in &mesh.vertices {
        mix_u64(&mut hash, vid.0);
        mix_u32_pair(&mut hash, p[0].to_bits(), p[1].to_bits());
        mix_u32(&mut hash, p[2].to_bits());
    }
    mix_u64(&mut hash, mesh.faces.len() as u64);
    for (&fid, f) in &mesh.faces {
        mix_u64(&mut hash, fid.0);
        let diag = match f.quad_diagonal {
            None => 0u32,
            Some(QuadDiagonal::ZeroTwo) => 1,
            Some(QuadDiagonal::OneThree) => 2,
        };
        let shading = match f.shading {
            FaceShading::Flat => 0u32,
            FaceShading::Smooth => 1,
        };
        mix_u32_pair(&mut hash, diag | (shading << 8), f.material);
        mix_u64(&mut hash, f.vertices.len() as u64);
        for &v in &f.vertices {
            mix_u64(&mut hash, v.0);
        }
        mix_u64(&mut hash, f.corner_uvs.len() as u64);
        for &uv in &f.corner_uvs {
            mix_u32_pair(&mut hash, uv[0].to_bits(), uv[1].to_bits());
        }
        mix_u64(&mut hash, f.hole_starts.len() as u64);
        for &s in &f.hole_starts {
            mix_u32(&mut hash, s);
        }
        mix_u64(&mut hash, f.hole_names.len() as u64);
        for name in &f.hole_names {
            mix_u64(&mut hash, name.len() as u64);
            mix_bytes(&mut hash, name.as_bytes());
        }
    }
    mix_u64(&mut hash, mesh.edges.len() as u64);
    for (&eid, e) in &mesh.edges {
        mix_u64(&mut hash, eid.0);
        mix_u64(&mut hash, e.vertices[0].0);
        mix_u64(&mut hash, e.vertices[1].0);
        mix_u32_pair(&mut hash, u32::from(e.seam), e.crease.to_bits());
    }
    mix_u64(&mut hash, mesh.game_attributes.colors.len() as u64);
    for (&fid, vals) in &mesh.game_attributes.colors {
        mix_u64(&mut hash, fid.0);
        mix_u64(&mut hash, vals.len() as u64);
        for &rgba in vals {
            mix_u32_pair(&mut hash, rgba[0].to_bits(), rgba[1].to_bits());
            mix_u32_pair(&mut hash, rgba[2].to_bits(), rgba[3].to_bits());
        }
    }
    mix_u64(&mut hash, mesh.game_attributes.uv1.len() as u64);
    for (&fid, vals) in &mesh.game_attributes.uv1 {
        mix_u64(&mut hash, fid.0);
        mix_u64(&mut hash, vals.len() as u64);
        for &uv in vals {
            mix_u32_pair(&mut hash, uv[0].to_bits(), uv[1].to_bits());
        }
    }
    finish_hash(hash)
}
fn mesh_geometry_fingerprint(mesh: &PolyMesh) -> u64 {
    let mut hash = 0x517c_c1b7_2722_0a95u64;
    mix_u64(&mut hash, mesh.vertices.len() as u64);
    for (&vid, &p) in &mesh.vertices {
        mix_u64(&mut hash, vid.0);
        mix_u32_pair(
            &mut hash,
            canonical_f32_bits(p[0]),
            canonical_f32_bits(p[1]),
        );
        mix_u32(&mut hash, canonical_f32_bits(p[2]));
    }
    mix_u64(&mut hash, mesh.faces.len() as u64);
    for (&fid, f) in &mesh.faces {
        mix_u64(&mut hash, fid.0);
        let diag = match f.quad_diagonal {
            None => 0u32,
            Some(QuadDiagonal::ZeroTwo) => 1,
            Some(QuadDiagonal::OneThree) => 2,
        };
        mix_u32(&mut hash, diag);
        mix_u64(&mut hash, f.vertices.len() as u64);
        for &v in &f.vertices {
            mix_u64(&mut hash, v.0);
        }
        mix_u64(&mut hash, f.hole_starts.len() as u64);
        for &s in &f.hole_starts {
            mix_u32(&mut hash, s);
        }
    }
    finish_hash(hash)
}
pub(crate) fn same_represented_geometry(a: &PolyMesh, b: &PolyMesh) -> bool {
    a.vertices.len() == b.vertices.len()
        && a.faces.len() == b.faces.len()
        && a.vertices
            .iter()
            .zip(&b.vertices)
            .all(|((ka, pa), (kb, pb))| {
                ka == kb
                    && pa[0].is_finite()
                    && pa[1].is_finite()
                    && pa[2].is_finite()
                    && pa[0] == pb[0]
                    && pa[1] == pb[1]
                    && pa[2] == pb[2]
            })
        && a.faces.iter().zip(&b.faces).all(|((ka, fa), (kb, fb))| {
            ka == kb
                && fa.quad_diagonal == fb.quad_diagonal
                && fa.vertices == fb.vertices
                && fa.hole_starts == fb.hole_starts
        })
}

impl FlatMeshSnapshot {
    #[inline]
    fn same_counts(&self, mesh: &PolyMesh) -> bool {
        self.next_id == mesh.next_id
            && self.vertices.len() == mesh.vertices.len()
            && self.faces_meta.len() == mesh.faces.len()
            && self.edges.len() == mesh.edges.len()
            && self.colors_meta.len() == mesh.game_attributes.colors.len()
            && self.uv1_meta.len() == mesh.game_attributes.uv1.len()
    }

    fn from_mesh(mesh: &PolyMesh, max_remaining: usize) -> Option<(Self, usize)> {
        let mut total_face_verts = 0usize;
        let mut total_face_uvs = 0usize;
        let mut total_hole_starts = 0usize;
        let mut total_hole_names = 0usize;
        let mut total_hole_name_bytes = 0usize;
        for f in mesh.faces.values() {
            total_face_verts = total_face_verts.checked_add(f.vertices.len())?;
            total_face_uvs = total_face_uvs.checked_add(f.corner_uvs.len())?;
            total_hole_starts = total_hole_starts.checked_add(f.hole_starts.len())?;
            total_hole_names = total_hole_names.checked_add(f.hole_names.len())?;
            for name in &f.hole_names {
                total_hole_name_bytes = total_hole_name_bytes.checked_add(name.len())?;
            }
        }
        let mut total_colors = 0usize;
        for vals in mesh.game_attributes.colors.values() {
            total_colors = total_colors.checked_add(vals.len())?;
        }
        let mut total_uv1 = 0usize;
        for vals in mesh.game_attributes.uv1.values() {
            total_uv1 = total_uv1.checked_add(vals.len())?;
        }
        let mut bytes = std::mem::size_of::<Self>();
        bytes = bytes.checked_add(
            mesh.vertices
                .len()
                .checked_mul(std::mem::size_of::<(VertexId, [u32; 3])>())?,
        )?;
        bytes = bytes.checked_add(mesh.edges.len().checked_mul(std::mem::size_of::<(
            EdgeId,
            [VertexId; 2],
            bool,
            u32,
        )>())?)?;
        bytes = bytes.checked_add(
            mesh.faces
                .len()
                .checked_mul(std::mem::size_of::<FlatFaceMeta>())?,
        )?;
        bytes =
            bytes.checked_add(total_face_verts.checked_mul(std::mem::size_of::<VertexId>())?)?;
        bytes = bytes.checked_add(total_face_uvs.checked_mul(std::mem::size_of::<[u32; 2]>())?)?;
        bytes = bytes.checked_add(total_hole_starts.checked_mul(std::mem::size_of::<u32>())?)?;
        bytes = bytes.checked_add(total_hole_names.checked_mul(std::mem::size_of::<String>())?)?;
        bytes = bytes.checked_add(total_hole_name_bytes)?;
        bytes = bytes.checked_add(
            mesh.game_attributes
                .colors
                .len()
                .checked_mul(std::mem::size_of::<(FaceId, u32)>())?,
        )?;
        bytes = bytes.checked_add(total_colors.checked_mul(std::mem::size_of::<[u32; 4]>())?)?;
        bytes = bytes.checked_add(
            mesh.game_attributes
                .uv1
                .len()
                .checked_mul(std::mem::size_of::<(FaceId, u32)>())?,
        )?;
        bytes = bytes.checked_add(total_uv1.checked_mul(std::mem::size_of::<[u32; 2]>())?)?;
        if bytes > MAX_KEY_BYTES || bytes > max_remaining {
            return None;
        }

        let mut full_hash = 0x517c_c1b7_2722_0a95u64;
        let mut geom_hash = 0x517c_c1b7_2722_0a95u64;
        mix_u64(&mut full_hash, mesh.next_id);
        mix_u64(&mut full_hash, mesh.vertices.len() as u64);
        mix_u64(&mut geom_hash, mesh.vertices.len() as u64);

        let mut vertices = Vec::with_capacity(mesh.vertices.len());
        for (&vid, &p) in &mesh.vertices {
            let bits = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
            vertices.push((vid, bits));
            mix_u64(&mut full_hash, vid.0);
            mix_u32_pair(&mut full_hash, bits[0], bits[1]);
            mix_u32(&mut full_hash, bits[2]);
            mix_u64(&mut geom_hash, vid.0);
            mix_u32_pair(
                &mut geom_hash,
                canonical_f32_bits(p[0]),
                canonical_f32_bits(p[1]),
            );
            mix_u32(&mut geom_hash, canonical_f32_bits(p[2]));
        }

        mix_u64(&mut full_hash, mesh.faces.len() as u64);
        mix_u64(&mut geom_hash, mesh.faces.len() as u64);
        let mut faces_meta = Vec::with_capacity(mesh.faces.len());
        let mut face_vertices = Vec::with_capacity(total_face_verts);
        let mut face_uvs = Vec::with_capacity(total_face_uvs);
        let mut face_hole_starts = Vec::with_capacity(total_hole_starts);
        let mut face_hole_names = Vec::with_capacity(total_hole_names);
        for (&fid, f) in &mesh.faces {
            faces_meta.push(FlatFaceMeta {
                id: fid,
                quad_diagonal: f.quad_diagonal,
                shading: f.shading,
                material: f.material,
                vert_len: f.vertices.len() as u32,
                uv_len: f.corner_uvs.len() as u32,
                hole_starts_len: f.hole_starts.len() as u32,
                hole_names_len: f.hole_names.len() as u32,
            });
            let diag = match f.quad_diagonal {
                None => 0u32,
                Some(QuadDiagonal::ZeroTwo) => 1,
                Some(QuadDiagonal::OneThree) => 2,
            };
            let shading = match f.shading {
                FaceShading::Flat => 0u32,
                FaceShading::Smooth => 1,
            };
            mix_u64(&mut full_hash, fid.0);
            mix_u32_pair(&mut full_hash, diag | (shading << 8), f.material);
            mix_u64(&mut full_hash, f.vertices.len() as u64);
            mix_u64(&mut geom_hash, fid.0);
            mix_u32(&mut geom_hash, diag);
            mix_u64(&mut geom_hash, f.vertices.len() as u64);
            for &v in &f.vertices {
                face_vertices.push(v);
                mix_u64(&mut full_hash, v.0);
                mix_u64(&mut geom_hash, v.0);
            }
            mix_u64(&mut full_hash, f.corner_uvs.len() as u64);
            for &uv in &f.corner_uvs {
                let u = [uv[0].to_bits(), uv[1].to_bits()];
                face_uvs.push(u);
                mix_u32_pair(&mut full_hash, u[0], u[1]);
            }
            mix_u64(&mut full_hash, f.hole_starts.len() as u64);
            mix_u64(&mut geom_hash, f.hole_starts.len() as u64);
            for &s in &f.hole_starts {
                face_hole_starts.push(s);
                mix_u32(&mut full_hash, s);
                mix_u32(&mut geom_hash, s);
            }
            mix_u64(&mut full_hash, f.hole_names.len() as u64);
            for name in &f.hole_names {
                face_hole_names.push(name.clone());
                mix_u64(&mut full_hash, name.len() as u64);
                mix_bytes(&mut full_hash, name.as_bytes());
            }
        }

        mix_u64(&mut full_hash, mesh.edges.len() as u64);
        let mut edges = Vec::with_capacity(mesh.edges.len());
        for (&eid, e) in &mesh.edges {
            let crease_bits = e.crease.to_bits();
            edges.push((eid, e.vertices, e.seam, crease_bits));
            mix_u64(&mut full_hash, eid.0);
            mix_u64(&mut full_hash, e.vertices[0].0);
            mix_u64(&mut full_hash, e.vertices[1].0);
            mix_u32_pair(&mut full_hash, u32::from(e.seam), crease_bits);
        }

        mix_u64(&mut full_hash, mesh.game_attributes.colors.len() as u64);
        let mut colors_meta = Vec::with_capacity(mesh.game_attributes.colors.len());
        let mut colors_data = Vec::with_capacity(total_colors);
        for (&fid, vals) in &mesh.game_attributes.colors {
            colors_meta.push((fid, vals.len() as u32));
            mix_u64(&mut full_hash, fid.0);
            mix_u64(&mut full_hash, vals.len() as u64);
            for &rgba in vals {
                let b = [
                    rgba[0].to_bits(),
                    rgba[1].to_bits(),
                    rgba[2].to_bits(),
                    rgba[3].to_bits(),
                ];
                colors_data.push(b);
                mix_u32_pair(&mut full_hash, b[0], b[1]);
                mix_u32_pair(&mut full_hash, b[2], b[3]);
            }
        }

        mix_u64(&mut full_hash, mesh.game_attributes.uv1.len() as u64);
        let mut uv1_meta = Vec::with_capacity(mesh.game_attributes.uv1.len());
        let mut uv1_data = Vec::with_capacity(total_uv1);
        for (&fid, vals) in &mesh.game_attributes.uv1 {
            uv1_meta.push((fid, vals.len() as u32));
            mix_u64(&mut full_hash, fid.0);
            mix_u64(&mut full_hash, vals.len() as u64);
            for &uv in vals {
                let b = [uv[0].to_bits(), uv[1].to_bits()];
                uv1_data.push(b);
                mix_u32_pair(&mut full_hash, b[0], b[1]);
            }
        }

        Some((
            Self {
                full_hash: finish_hash(full_hash),
                geom_hash: finish_hash(geom_hash),
                next_id: mesh.next_id,
                vertices,
                edges,
                faces_meta,
                face_vertices,
                face_uvs,
                face_hole_starts,
                face_hole_names,
                colors_meta,
                colors_data,
                uv1_meta,
                uv1_data,
            },
            bytes,
        ))
    }

    fn matches_mesh(&self, mesh: &PolyMesh) -> bool {
        if !self.same_counts(mesh) {
            return false;
        }
        for (&(ka, pa), (&kb, &pb)) in self.vertices.iter().zip(&mesh.vertices) {
            if ka != kb
                || pa[0] != pb[0].to_bits()
                || pa[1] != pb[1].to_bits()
                || pa[2] != pb[2].to_bits()
            {
                return false;
            }
        }
        for (&(ka, eva, sea, ca), (&kb, eb)) in self.edges.iter().zip(&mesh.edges) {
            if ka != kb || eva != eb.vertices || sea != eb.seam || ca != eb.crease.to_bits() {
                return false;
            }
        }
        let mut v_off = 0usize;
        let mut uv_off = 0usize;
        let mut hs_off = 0usize;
        let mut hn_off = 0usize;
        for (meta, (&kb, fb)) in self.faces_meta.iter().zip(&mesh.faces) {
            let vl = meta.vert_len as usize;
            let uvl = meta.uv_len as usize;
            let hsl = meta.hole_starts_len as usize;
            let hnl = meta.hole_names_len as usize;
            if meta.id != kb
                || meta.quad_diagonal != fb.quad_diagonal
                || meta.shading != fb.shading
                || meta.material != fb.material
                || vl != fb.vertices.len()
                || uvl != fb.corner_uvs.len()
                || hsl != fb.hole_starts.len()
                || hnl != fb.hole_names.len()
                || self.face_vertices[v_off..v_off + vl] != fb.vertices[..]
                || self.face_hole_starts[hs_off..hs_off + hsl] != fb.hole_starts[..]
                || self.face_hole_names[hn_off..hn_off + hnl] != fb.hole_names[..]
            {
                return false;
            }
            for (&ua, &ub) in self.face_uvs[uv_off..uv_off + uvl]
                .iter()
                .zip(&fb.corner_uvs)
            {
                if ua[0] != ub[0].to_bits() || ua[1] != ub[1].to_bits() {
                    return false;
                }
            }
            v_off += vl;
            uv_off += uvl;
            hs_off += hsl;
            hn_off += hnl;
        }
        let mut c_off = 0usize;
        for (&(ka, len), (&kb, vb)) in self.colors_meta.iter().zip(&mesh.game_attributes.colors) {
            let l = len as usize;
            if ka != kb || l != vb.len() {
                return false;
            }
            for (&xa, &xb) in self.colors_data[c_off..c_off + l].iter().zip(vb) {
                if xa[0] != xb[0].to_bits()
                    || xa[1] != xb[1].to_bits()
                    || xa[2] != xb[2].to_bits()
                    || xa[3] != xb[3].to_bits()
                {
                    return false;
                }
            }
            c_off += l;
        }
        let mut u1_off = 0usize;
        for (&(ka, len), (&kb, vb)) in self.uv1_meta.iter().zip(&mesh.game_attributes.uv1) {
            let l = len as usize;
            if ka != kb || l != vb.len() {
                return false;
            }
            for (&xa, &xb) in self.uv1_data[u1_off..u1_off + l].iter().zip(vb) {
                if xa[0] != xb[0].to_bits() || xa[1] != xb[1].to_bits() {
                    return false;
                }
            }
            u1_off += l;
        }
        true
    }

    fn matches_geometry(&self, mesh: &PolyMesh) -> bool {
        if self.vertices.len() != mesh.vertices.len() || self.faces_meta.len() != mesh.faces.len() {
            return false;
        }
        for (&(ka, pa_bits), (&kb, &pb)) in self.vertices.iter().zip(&mesh.vertices) {
            let pa0 = f32::from_bits(pa_bits[0]);
            let pa1 = f32::from_bits(pa_bits[1]);
            let pa2 = f32::from_bits(pa_bits[2]);
            if ka != kb
                || !pa0.is_finite()
                || !pa1.is_finite()
                || !pa2.is_finite()
                || pa0 != pb[0]
                || pa1 != pb[1]
                || pa2 != pb[2]
            {
                return false;
            }
        }
        let mut v_off = 0usize;
        let mut hs_off = 0usize;
        for (meta, (&kb, fb)) in self.faces_meta.iter().zip(&mesh.faces) {
            let vl = meta.vert_len as usize;
            let hsl = meta.hole_starts_len as usize;
            if meta.id != kb
                || meta.quad_diagonal != fb.quad_diagonal
                || vl != fb.vertices.len()
                || hsl != fb.hole_starts.len()
                || self.face_vertices[v_off..v_off + vl] != fb.vertices[..]
                || self.face_hole_starts[hs_off..hs_off + hsl] != fb.hole_starts[..]
            {
                return false;
            }
            v_off += vl;
            hs_off += hsl;
        }
        true
    }
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

/// Reuse successful complete exact intersection audits during `operation` on
/// this thread. Structural/attribute/triangulation and index construction checks
/// still run for every call. Nested scopes share the outer scope's bounded
/// proofs; its exit (including unwinding) discards them. No proof is serialized.
pub fn with_intersection_audit_reuse<R>(operation: impl FnOnce() -> R) -> R {
    let owner = CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_some() {
            false
        } else {
            *slot = Some(Cache::default());
            true
        }
    });
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            if self.0 {
                CACHE.with(|slot| *slot.borrow_mut() = None);
            }
        }
    }
    let _guard = Guard(owner);
    operation()
}
fn key_bytes(index: &SpatialIndex) -> Option<usize> {
    let bytes = index
        .triangles
        .len()
        .checked_mul(std::mem::size_of::<(FaceId, ContactTriangleIdentity)>())?;
    (bytes <= MAX_KEY_BYTES).then_some(bytes)
}
pub(super) fn contains(index: &SpatialIndex) -> bool {
    if key_bytes(index).is_none() {
        return false;
    }
    CACHE.with(|slot| {
        slot.borrow().as_ref().is_some_and(|cache| {
            if !cache
                .entries
                .iter()
                .any(|(_, key)| key.len() == index.triangles.len())
            {
                return false;
            }
            let hash = fingerprint(index);
            cache.entries.iter().any(|(saved_hash, key)| {
                *saved_hash == hash
                    && key.len() == index.triangles.len()
                    && key
                        .iter()
                        .zip(&index.triangles)
                        .all(|((face, saved), triangle)| {
                            *face == triangle.face
                                && *saved == ContactTriangleIdentity::of(triangle)
                        })
            })
        })
    })
}
pub(super) fn remember(index: &SpatialIndex) {
    let Some(bytes) = key_bytes(index) else {
        return;
    };
    CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(cache) = slot.as_mut() else { return };
        // Check all bounds before allocating the owned key. Exact ordered
        // identities fix BVH construction, pair order/budget and predicate inputs.
        if cache.entries.len() >= MAX_ENTRIES || bytes > MAX_BYTES - cache.bytes {
            return;
        }
        let hash = fingerprint(index);
        if cache.entries.iter().any(|(saved_hash, key)| {
            *saved_hash == hash
                && key.len() == index.triangles.len()
                && key
                    .iter()
                    .zip(&index.triangles)
                    .all(|((face, saved), triangle)| {
                        *face == triangle.face && *saved == ContactTriangleIdentity::of(triangle)
                    })
        }) {
            return;
        }
        cache.entries.push((
            hash,
            index
                .triangles
                .iter()
                .map(|t| (t.face, ContactTriangleIdentity::of(t)))
                .collect(),
        ));
        cache.bytes += bytes;
    });
}
pub(crate) fn contains_mesh(mesh: &PolyMesh) -> bool {
    CACHE.with(|slot| {
        slot.borrow().as_ref().is_some_and(|cache| {
            if !cache.mesh_entries.iter().any(|s| s.same_counts(mesh)) {
                return false;
            }
            let hash = mesh_fingerprint(mesh);
            cache
                .mesh_entries
                .iter()
                .any(|s| s.full_hash == hash && s.matches_mesh(mesh))
        })
    })
}
/// Returns `true` when this thread-local audit scope already certified a mesh
/// with identical represented 3D geometry (vertex IDs, exact mathematical f32
/// coordinates, face IDs, corner vertex lists, hole starts, and quad diagonals).
/// Callers MUST still run full structural/attribute/UV/edge validation.
pub(crate) fn contains_geometry(mesh: &PolyMesh) -> bool {
    CACHE.with(|slot| {
        slot.borrow().as_ref().is_some_and(|cache| {
            if !cache.mesh_entries.iter().any(|s| {
                s.vertices.len() == mesh.vertices.len() && s.faces_meta.len() == mesh.faces.len()
            }) {
                return false;
            }
            let geom_hash = mesh_geometry_fingerprint(mesh);
            cache
                .mesh_entries
                .iter()
                .any(|s| s.geom_hash == geom_hash && s.matches_geometry(mesh))
        })
    })
}
pub(crate) fn remember_mesh(mesh: &PolyMesh) {
    CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(cache) = slot.as_mut() else { return };
        if cache.mesh_entries.iter().any(|s| s.same_counts(mesh)) {
            let hash = mesh_fingerprint(mesh);
            if cache
                .mesh_entries
                .iter()
                .any(|s| s.full_hash == hash && s.matches_mesh(mesh))
            {
                return;
            }
        }
        if cache.mesh_entries.len() >= MAX_ENTRIES {
            return;
        }
        let Some((snapshot, bytes)) =
            FlatMeshSnapshot::from_mesh(mesh, MAX_BYTES - cache.mesh_bytes)
        else {
            return;
        };
        cache.mesh_entries.push(snapshot);
        cache.mesh_bytes += bytes;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proof_requires_raw_bits_vertex_face_and_triangle_order() {
        with_intersection_audit_reuse(|| {
            let mesh = crate::obj::import_obj(
                "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf 1 2 3\nf 2 4 3\n",
                &crate::obj::ImportOptions::default(),
                1,
            )
            .unwrap()
            .mesh;
            let mut index = SpatialIndex::new(&mesh).unwrap();
            remember(&index);
            assert!(contains(&index));
            index.triangles[0].raw[0][2] = -0.0;
            assert!(!contains(&index));
            index.triangles[0].raw[0][2] = 0.0;
            assert!(contains(&index));
            index.triangles.swap(0, 1);
            assert!(!contains(&index));
            index.triangles.swap(0, 1);
            index.triangles[0].face.0 += 1;
            assert!(!contains(&index));
            index.triangles[0].face.0 -= 1;
            index.triangles[0].vertices.swap(0, 1);
            assert!(!contains(&index));
        });
    }
    #[test]
    fn nested_scope_and_unwind_discard_only_outer_proofs() {
        assert!(CACHE.with(|slot| slot.borrow().is_none()));
        let result = std::panic::catch_unwind(|| {
            with_intersection_audit_reuse(|| {
                let index = SpatialIndex::new(&crate::PolyMesh::default()).unwrap();
                remember(&index);
                assert!(contains(&index));
                with_intersection_audit_reuse(|| assert!(contains(&index)));
                assert!(contains(&index));
                panic!("scope cleanup");
            })
        });
        assert!(result.is_err());
        assert!(CACHE.with(|slot| slot.borrow().is_none()));
        with_intersection_audit_reuse(|| {
            let index = SpatialIndex::new(&crate::PolyMesh::default()).unwrap();
            assert!(!contains(&index));
        });
    }
    #[test]
    fn mesh_proof_requires_exact_bits_across_all_fields() {
        let base = crate::obj::import_obj(
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf 1 2 3\nf 2 4 3\n",
            &crate::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        // Outside scope: no-op.
        remember_mesh(&base);
        assert!(!contains_mesh(&base));
        with_intersection_audit_reuse(|| {
            remember_mesh(&base);
            assert!(contains_mesh(&base));

            let mut m = base.clone();
            m.vertices.values_mut().next().unwrap()[2] = -0.0;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.faces.values_mut().next().unwrap().corner_uvs[0][0] = -0.0;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.faces.values_mut().next().unwrap().shading = FaceShading::Smooth;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.faces.values_mut().next().unwrap().material = 7;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.edges.values_mut().next().unwrap().seam = true;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.edges.values_mut().next().unwrap().crease = 0.25;
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            let fid = *m.faces.keys().next().unwrap();
            m.game_attributes.uv1.insert(fid, vec![[0., 0.]; 3]);
            assert!(!contains_mesh(&m));

            let mut m = base.clone();
            m.next_id += 1;
            assert!(!contains_mesh(&m));
        });
        with_intersection_audit_reuse(|| {
            assert!(!contains_mesh(&base));
            assert!(!contains_geometry(&base));
        });
    }

    #[test]
    fn geometry_proof_matches_attributes_only_and_rejects_any_geometric_change() {
        let base = crate::obj::import_obj(
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n",
            &crate::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        with_intersection_audit_reuse(|| {
            remember_mesh(&base);
            assert!(contains_geometry(&base));

            // Attribute-only changes preserve represented geometry.
            let mut attr = base.clone();
            let fid = *attr.faces.keys().next().unwrap();
            attr.faces.get_mut(&fid).unwrap().material = 5;
            attr.faces.get_mut(&fid).unwrap().shading = FaceShading::Smooth;
            attr.faces.get_mut(&fid).unwrap().corner_uvs[0] = [0.25, 0.75];
            attr.edges.values_mut().next().unwrap().seam = true;
            attr.edges.values_mut().next().unwrap().crease = 0.5;
            attr.game_attributes.uv1.insert(fid, vec![[0., 0.]; 4]);
            attr.next_id += 10;
            assert!(!contains_mesh(&attr));
            assert!(contains_geometry(&attr));

            // 1 ULP position change must NOT match geometry proof.
            let mut moved = base.clone();
            let v0 = moved.vertices.values_mut().next().unwrap();
            v0[0] = f32::from_bits(v0[0].to_bits() + 1);
            assert!(!contains_geometry(&moved));

            // Signed zero (-0.0 vs +0.0) represents the identical mathematical
            // real coordinate 0 (which evaluates to integer 0 in all exact
            // contact predicates), while full mesh proof still requires exact bits.
            let mut neg_zero = base.clone();
            neg_zero.vertices.values_mut().next().unwrap()[2] = -0.0;
            assert!(!contains_mesh(&neg_zero));
            assert!(contains_geometry(&neg_zero));

            // Non-finite coordinates must never match geometry proof.
            let mut nan_v = base.clone();
            nan_v.vertices.values_mut().next().unwrap()[2] = f32::NAN;
            assert!(!contains_geometry(&nan_v));

            // Quad diagonal change must NOT match geometry proof.
            let mut diag = base.clone();
            diag.faces.get_mut(&fid).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
            assert!(!contains_geometry(&diag));

            // Re-remembering an already-present mesh must not grow cache entries.
            let before_len = CACHE.with(|s| s.borrow().as_ref().unwrap().mesh_entries.len());
            remember_mesh(&base);
            let after_len = CACHE.with(|s| s.borrow().as_ref().unwrap().mesh_entries.len());
            assert_eq!(before_len, after_len);
        });
    }
}
