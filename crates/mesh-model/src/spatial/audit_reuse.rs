//! Ephemeral proof reuse for one synchronous recovery operation. Only this
//! module's fixed represented-f32 intersection policy can populate or query it.
use super::{ContactTriangleIdentity, FaceId, SpatialIndex};
use std::cell::RefCell;

const MAX_ENTRIES: usize = 64;
const MAX_KEY_BYTES: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
type Key = Vec<(FaceId, ContactTriangleIdentity)>;
#[derive(Default)]
struct Cache {
    entries: Vec<(u64, Key)>,
    bytes: usize,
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
}
