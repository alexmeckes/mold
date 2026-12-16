//! Fast deterministic non-cryptographic hasher and flat vertex lookup for internal tables.
use crate::VertexId;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

const SEED: u64 = 0x517c_c1b7_2722_0a95;
const MUL: u64 = 0x9e37_79b9_7f4a_7c15;

pub(crate) struct FastHasher(u64);

impl Default for FastHasher {
    #[inline]
    fn default() -> Self {
        Self(SEED)
    }
}

impl FastHasher {
    #[inline]
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(MUL);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let (chunk, rest) = bytes.split_at(8);
            self.mix(u64::from_le_bytes(chunk.try_into().unwrap()));
            bytes = rest;
        }
        if !bytes.is_empty() {
            let mut tail = 0u64;
            for (i, &b) in bytes.iter().enumerate() {
                tail |= u64::from(b) << (i * 8);
            }
            self.mix(tail ^ ((bytes.len() as u64) << 56));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.mix(u64::from(i));
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.mix(u64::from(i));
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix(u64::from(i));
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
}

pub(crate) type FastBuildHasher = BuildHasherDefault<FastHasher>;
pub(crate) type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
pub(crate) type FastHashSet<K> = HashSet<K, FastBuildHasher>;

#[inline]
pub(crate) fn map_with_capacity<K, V>(capacity: usize) -> FastHashMap<K, V> {
    HashMap::with_capacity_and_hasher(capacity, FastBuildHasher::default())
}

#[inline]
pub(crate) fn set_with_capacity<K>(capacity: usize) -> FastHashSet<K> {
    HashSet::with_capacity_and_hasher(capacity, FastBuildHasher::default())
}

/// Dense direct-indexed `VertexId -> u32` lookup table when vertex IDs are
/// reasonably contiguous, falling back to `FastHashMap` for sparse ID spaces.
pub(crate) enum VertexLookup {
    Flat { min_id: u64, table: Vec<u32> },
    Map(FastHashMap<VertexId, u32>),
}

impl VertexLookup {
    pub(crate) fn from_vertices<T>(vertices: &BTreeMap<VertexId, T>) -> Self {
        let count = vertices.len();
        if count == 0 {
            return Self::Flat {
                min_id: 0,
                table: Vec::new(),
            };
        }
        let min_id = vertices.first_key_value().unwrap().0.0;
        let max_id = vertices.last_key_value().unwrap().0.0;
        let span = max_id - min_id;
        let limit = (count.max(64) as u64).saturating_mul(4);
        if span <= limit && (count as u64) < u64::from(u32::MAX) {
            let mut table = vec![u32::MAX; (span as usize) + 1];
            for (i, &vid) in vertices.keys().enumerate() {
                table[(vid.0 - min_id) as usize] = i as u32;
            }
            Self::Flat { min_id, table }
        } else {
            let mut map = map_with_capacity(count);
            for (i, &vid) in vertices.keys().enumerate() {
                map.insert(vid, i as u32);
            }
            Self::Map(map)
        }
    }

    #[inline]
    pub(crate) fn get(&self, id: VertexId) -> Option<u32> {
        match self {
            Self::Flat { min_id, table } => {
                let offset = id.0.checked_sub(*min_id)?;
                let idx = *table.get(offset as usize)?;
                (idx != u32::MAX).then_some(idx)
            }
            Self::Map(map) => map.get(&id).copied(),
        }
    }
}
