//! Ephemeral proof reuse for one synchronous recovery operation. Only this
//! module's fixed represented-f32 intersection policy can populate or query it.
use super::{ContactTriangleIdentity, FaceId, PolyMesh, SpatialIndex};
use crate::{FaceShading, PolyEdge, PolyFace, QuadDiagonal, VertexId};
use std::cell::RefCell;

const MAX_ENTRIES: usize = 64;
const MAX_KEY_BYTES: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
type Key = Vec<(FaceId, ContactTriangleIdentity)>;
#[derive(Default)]
struct Cache {
    entries: Vec<(u64, Key)>,
    bytes: usize,
    mesh_entries: Vec<(u64, PolyMesh)>,
    mesh_bytes: usize,
}
fn fnv1a_u64(hash: &mut u64, value: u64) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}
fn fnv1a_u32(hash: &mut u64, value: u32) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}
fn fnv1a_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}
fn fingerprint(index: &SpatialIndex) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv1a_u64(&mut hash, index.triangles.len() as u64);
    for t in &index.triangles {
        fnv1a_u64(&mut hash, t.face.0);
        for v in t.vertices {
            fnv1a_u64(&mut hash, v.0);
        }
        for p in t.raw {
            for coord in p {
                fnv1a_u32(&mut hash, coord.to_bits());
            }
        }
    }
    hash
}
fn mesh_fingerprint(mesh: &PolyMesh) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv1a_u64(&mut hash, mesh.next_id);
    fnv1a_u64(&mut hash, mesh.vertices.len() as u64);
    for (&vid, &p) in &mesh.vertices {
        fnv1a_u64(&mut hash, vid.0);
        for coord in p {
            fnv1a_u32(&mut hash, coord.to_bits());
        }
    }
    fnv1a_u64(&mut hash, mesh.faces.len() as u64);
    for (&fid, f) in &mesh.faces {
        fnv1a_u64(&mut hash, fid.0);
        let diag = match f.quad_diagonal {
            None => 0u32,
            Some(QuadDiagonal::ZeroTwo) => 1,
            Some(QuadDiagonal::OneThree) => 2,
        };
        fnv1a_u32(&mut hash, diag);
        let shading = match f.shading {
            FaceShading::Flat => 0u32,
            FaceShading::Smooth => 1,
        };
        fnv1a_u32(&mut hash, shading);
        fnv1a_u32(&mut hash, f.material);
        fnv1a_u64(&mut hash, f.vertices.len() as u64);
        for &v in &f.vertices {
            fnv1a_u64(&mut hash, v.0);
        }
        fnv1a_u64(&mut hash, f.corner_uvs.len() as u64);
        for &uv in &f.corner_uvs {
            fnv1a_u32(&mut hash, uv[0].to_bits());
            fnv1a_u32(&mut hash, uv[1].to_bits());
        }
        fnv1a_u64(&mut hash, f.hole_starts.len() as u64);
        for &s in &f.hole_starts {
            fnv1a_u32(&mut hash, s);
        }
        fnv1a_u64(&mut hash, f.hole_names.len() as u64);
        for name in &f.hole_names {
            fnv1a_u64(&mut hash, name.len() as u64);
            fnv1a_bytes(&mut hash, name.as_bytes());
        }
    }
    fnv1a_u64(&mut hash, mesh.edges.len() as u64);
    for (&eid, e) in &mesh.edges {
        fnv1a_u64(&mut hash, eid.0);
        fnv1a_u64(&mut hash, e.vertices[0].0);
        fnv1a_u64(&mut hash, e.vertices[1].0);
        fnv1a_u32(&mut hash, u32::from(e.seam));
        fnv1a_u32(&mut hash, e.crease.to_bits());
    }
    fnv1a_u64(&mut hash, mesh.game_attributes.colors.len() as u64);
    for (&fid, vals) in &mesh.game_attributes.colors {
        fnv1a_u64(&mut hash, fid.0);
        fnv1a_u64(&mut hash, vals.len() as u64);
        for &rgba in vals {
            for c in rgba {
                fnv1a_u32(&mut hash, c.to_bits());
            }
        }
    }
    fnv1a_u64(&mut hash, mesh.game_attributes.uv1.len() as u64);
    for (&fid, vals) in &mesh.game_attributes.uv1 {
        fnv1a_u64(&mut hash, fid.0);
        fnv1a_u64(&mut hash, vals.len() as u64);
        for &uv in vals {
            fnv1a_u32(&mut hash, uv[0].to_bits());
            fnv1a_u32(&mut hash, uv[1].to_bits());
        }
    }
    hash
}
fn mesh_bit_eq(a: &PolyMesh, b: &PolyMesh) -> bool {
    a.next_id == b.next_id
        && a.vertices.len() == b.vertices.len()
        && a.faces.len() == b.faces.len()
        && a.edges.len() == b.edges.len()
        && a.game_attributes.colors.len() == b.game_attributes.colors.len()
        && a.game_attributes.uv1.len() == b.game_attributes.uv1.len()
        && a.vertices
            .iter()
            .zip(&b.vertices)
            .all(|((ka, pa), (kb, pb))| ka == kb && pa.map(f32::to_bits) == pb.map(f32::to_bits))
        && a.edges.iter().zip(&b.edges).all(|((ka, ea), (kb, eb))| {
            ka == kb
                && ea.vertices == eb.vertices
                && ea.seam == eb.seam
                && ea.crease.to_bits() == eb.crease.to_bits()
        })
        && a.faces.iter().zip(&b.faces).all(|((ka, fa), (kb, fb))| {
            ka == kb
                && fa.quad_diagonal == fb.quad_diagonal
                && fa.shading == fb.shading
                && fa.material == fb.material
                && fa.vertices == fb.vertices
                && fa.hole_starts == fb.hole_starts
                && fa.hole_names == fb.hole_names
                && fa.corner_uvs.len() == fb.corner_uvs.len()
                && fa
                    .corner_uvs
                    .iter()
                    .zip(&fb.corner_uvs)
                    .all(|(u, v)| u.map(f32::to_bits) == v.map(f32::to_bits))
        })
        && a.game_attributes
            .colors
            .iter()
            .zip(&b.game_attributes.colors)
            .all(|((ka, va), (kb, vb))| {
                ka == kb
                    && va.len() == vb.len()
                    && va
                        .iter()
                        .zip(vb)
                        .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
            })
        && a.game_attributes
            .uv1
            .iter()
            .zip(&b.game_attributes.uv1)
            .all(|((ka, va), (kb, vb))| {
                ka == kb
                    && va.len() == vb.len()
                    && va
                        .iter()
                        .zip(vb)
                        .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
            })
}
fn mesh_entry_bytes(mesh: &PolyMesh) -> Option<usize> {
    let mut bytes = std::mem::size_of::<PolyMesh>();
    bytes = bytes.checked_add(
        mesh.vertices
            .len()
            .checked_mul(std::mem::size_of::<(VertexId, [f32; 3])>())?,
    )?;
    bytes = bytes.checked_add(
        mesh.edges
            .len()
            .checked_mul(std::mem::size_of::<(crate::EdgeId, PolyEdge)>())?,
    )?;
    for f in mesh.faces.values() {
        bytes = bytes.checked_add(std::mem::size_of::<(FaceId, PolyFace)>())?;
        bytes = bytes.checked_add(
            f.vertices
                .len()
                .checked_mul(std::mem::size_of::<VertexId>())?,
        )?;
        bytes = bytes.checked_add(
            f.corner_uvs
                .len()
                .checked_mul(std::mem::size_of::<[f32; 2]>())?,
        )?;
        bytes = bytes.checked_add(
            f.hole_starts
                .len()
                .checked_mul(std::mem::size_of::<u32>())?,
        )?;
        for name in &f.hole_names {
            bytes = bytes.checked_add(std::mem::size_of::<String>())?;
            bytes = bytes.checked_add(name.len())?;
        }
    }
    for vals in mesh.game_attributes.colors.values() {
        bytes = bytes.checked_add(std::mem::size_of::<(FaceId, Vec<[f32; 4]>)>())?;
        bytes = bytes.checked_add(vals.len().checked_mul(std::mem::size_of::<[f32; 4]>())?)?;
    }
    for vals in mesh.game_attributes.uv1.values() {
        bytes = bytes.checked_add(std::mem::size_of::<(FaceId, Vec<[f32; 2]>)>())?;
        bytes = bytes.checked_add(vals.len().checked_mul(std::mem::size_of::<[f32; 2]>())?)?;
    }
    (bytes <= MAX_KEY_BYTES).then_some(bytes)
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
            if cache.entries.is_empty() {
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
            if cache.mesh_entries.is_empty() {
                return false;
            }
            if mesh_entry_bytes(mesh).is_none() {
                return false;
            }
            let hash = mesh_fingerprint(mesh);
            cache
                .mesh_entries
                .iter()
                .any(|(saved_hash, saved)| *saved_hash == hash && mesh_bit_eq(saved, mesh))
        })
    })
}
pub(crate) fn remember_mesh(mesh: &PolyMesh) {
    CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(cache) = slot.as_mut() else { return };
        let Some(bytes) = mesh_entry_bytes(mesh) else {
            return;
        };
        if cache.mesh_entries.len() >= MAX_ENTRIES || bytes > MAX_BYTES - cache.mesh_bytes {
            return;
        }
        let hash = mesh_fingerprint(mesh);
        if cache
            .mesh_entries
            .iter()
            .any(|(saved_hash, saved)| *saved_hash == hash && mesh_bit_eq(saved, mesh))
        {
            return;
        }
        cache.mesh_entries.push((hash, mesh.clone()));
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
        });
    }
}
