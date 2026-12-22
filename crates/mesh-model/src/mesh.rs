//! Core logical polygon mesh types, identifiers, errors, and basic helpers.
use crate::{FaceShading, QuadDiagonal, diagnostics, game, spatial};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! id {
    ($n:ident) => {
        #[derive(
            Clone,
            Copy,
            Debug,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
            schemars::JsonSchema,
        )]
        pub struct $n(pub u64);
        impl From<u64> for $n {
            fn from(value: u64) -> Self {
                Self(value)
            }
        }
    };
}
id!(VertexId);
id!(FaceId);
id!(EdgeId);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyFace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad_diagonal: Option<QuadDiagonal>,
    #[serde(default, skip_serializing_if = "FaceShading::is_flat")]
    pub shading: FaceShading,
    pub vertices: Vec<VertexId>,
    pub corner_uvs: Vec<[f32; 2]>,
    pub material: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_starts: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_names: Vec<String>,
}

impl PolyFace {
    pub(crate) fn has_valid_rings(&self) -> bool {
        if self.hole_starts.is_empty() && self.hole_names.is_empty() {
            return (3..=64).contains(&self.vertices.len());
        }
        self.ring_ranges().is_ok()
    }

    pub fn ring_ranges(&self) -> Result<Vec<std::ops::Range<usize>>, ModelError> {
        let n = self.vertices.len();
        if self.hole_starts.is_empty() && self.hole_names.is_empty() {
            if !(3..=64).contains(&n) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            #[allow(clippy::single_range_in_vec_init)]
            return Ok(vec![0..n]);
        }
        if n > 1024
            || self.hole_starts.len() > 16
            || self.hole_names.len() != self.hole_starts.len()
        {
            return Err(unsupported("profile boundary budget or hole-name count"));
        }
        let mut names = BTreeSet::new();
        for name in &self.hole_names {
            if name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                || !names.insert(name)
            {
                return Err(invalid(
                    "hole names must be unique ASCII alphanumeric/_.- strings of 1..64 bytes",
                ));
            }
        }
        let mut starts = Vec::with_capacity(self.hole_starts.len() + 2);
        starts.push(0);
        starts.extend(self.hole_starts.iter().map(|&s| s as usize));
        starts.push(n);
        let mut ranges = Vec::with_capacity(starts.len() - 1);
        for pair in starts.windows(2) {
            if pair[1] <= pair[0] || pair[1] > n || !(3..=64).contains(&(pair[1] - pair[0])) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            ranges.push(pair[0]..pair[1]);
        }
        Ok(ranges)
    }

    pub fn rings(&self) -> Result<Vec<&[VertexId]>, ModelError> {
        Ok(self
            .ring_ranges()?
            .into_iter()
            .map(|r| &self.vertices[r])
            .collect())
    }

    pub fn boundary_corner_pairs(&self) -> Result<Vec<(usize, usize)>, ModelError> {
        if self.hole_starts.is_empty() && self.hole_names.is_empty() {
            let n = self.vertices.len();
            if !(3..=64).contains(&n) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            let mut edges = Vec::with_capacity(n);
            for i in 0..n {
                edges.push((i, if i + 1 == n { 0 } else { i + 1 }));
            }
            return Ok(edges);
        }
        let mut edges = Vec::with_capacity(self.vertices.len());
        for r in self.ring_ranges()? {
            for i in r.clone() {
                edges.push((i, if i + 1 == r.end { r.start } else { i + 1 }));
            }
        }
        Ok(edges)
    }

    /// Zero-allocation boundary edge iteration for hole-free faces; validates holes when present.
    pub(crate) fn for_each_boundary_edge(
        &self,
        mut f: impl FnMut([VertexId; 2]),
    ) -> Result<(), ModelError> {
        if self.hole_starts.is_empty() && self.hole_names.is_empty() {
            let n = self.vertices.len();
            if !(3..=64).contains(&n) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            for i in 0..n {
                let j = if i + 1 == n { 0 } else { i + 1 };
                f([self.vertices[i], self.vertices[j]]);
            }
            return Ok(());
        }
        for r in self.ring_ranges()? {
            for i in r.clone() {
                let j = if i + 1 == r.end { r.start } else { i + 1 };
                f([self.vertices[i], self.vertices[j]]);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyEdge {
    pub vertices: [VertexId; 2],
    pub seam: bool,
    pub crease: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyMesh {
    #[serde(default, skip_serializing_if = "game::Attributes::is_empty")]
    pub game_attributes: game::Attributes,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub vertices: BTreeMap<VertexId, [f32; 3]>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub faces: BTreeMap<FaceId, PolyFace>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub edges: BTreeMap<EdgeId, PolyEdge>,
    pub next_id: u64,
}

pub(crate) fn parse_canonical_u64(s: &str) -> Option<u64> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes == b"0" {
        return Some(0);
    }
    if !(b'1'..=b'9').contains(&bytes[0]) {
        return None;
    }
    let mut value = 0u64;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
    }
    Some(value)
}

// Tagged command/operation enums buffer map keys as strings. Decode mesh maps
// explicitly so nested Boolean operands round-trip without relaxing scalar ID types.
pub(crate) fn deserialize_id_map<'de, D, K, V>(d: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: From<u64> + Ord,
    V: Deserialize<'de>,
{
    struct CanonicalKey(u64);
    impl<'de> Deserialize<'de> for CanonicalKey {
        fn deserialize<D2: serde::Deserializer<'de>>(deserializer: D2) -> Result<Self, D2::Error> {
            struct KeyVisitor;
            impl<'de> serde::de::Visitor<'de> for KeyVisitor {
                type Value = CanonicalKey;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("a canonical unsigned decimal ID string")
                }
                fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                    parse_canonical_u64(v).map(CanonicalKey).ok_or_else(|| {
                        E::custom("mesh ID map keys must be canonical unsigned decimals")
                    })
                }
            }
            deserializer.deserialize_str(KeyVisitor)
        }
    }

    struct IdMapVisitor<K, V>(std::marker::PhantomData<(K, V)>);
    impl<'de, K, V> serde::de::Visitor<'de> for IdMapVisitor<K, V>
    where
        K: From<u64> + Ord,
        V: Deserialize<'de>,
    {
        type Value = BTreeMap<K, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map keyed by canonical unsigned decimal IDs")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((CanonicalKey(id), value)) = map.next_entry::<CanonicalKey, V>()? {
                result.insert(K::from(id), value);
            }
            Ok(result)
        }
    }
    d.deserialize_map(IdMapVisitor(std::marker::PhantomData))
}

impl Default for PolyMesh {
    fn default() -> Self {
        Self {
            vertices: BTreeMap::new(),
            faces: BTreeMap::new(),
            edges: BTreeMap::new(),
            next_id: 1,
            game_attributes: Default::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("{0}")]
    Diagnostic(Box<diagnostics::Diagnostic>),
    #[error("geometric intersections: {diagnostics:?}")]
    Intersection {
        diagnostics: Vec<spatial::IntersectionDiagnostic>,
        /// IDs in diagnostics belong to this unpublished candidate. Callers
        /// retaining stable identities must reserve through this high-water mark.
        candidate_next_id: u64,
    },
    #[error("invalid model: {0}")]
    Invalid(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
}

impl From<mold_runtime::RuntimeError> for ModelError {
    fn from(err: mold_runtime::RuntimeError) -> Self {
        Self::Invalid(err.to_string())
    }
}

impl From<mesh_textures::TextureError> for ModelError {
    fn from(err: mesh_textures::TextureError) -> Self {
        Self::Invalid(err.to_string())
    }
}

pub(crate) fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}

pub(crate) fn unsupported(s: impl Into<String>) -> ModelError {
    ModelError::Unsupported(s.into())
}

pub(crate) const IDENTITY: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

pub(crate) fn key(mut e: [VertexId; 2]) -> [VertexId; 2] {
    e.sort();
    e
}

pub(crate) fn alloc(m: &mut PolyMesh) -> Result<u64, ModelError> {
    let id = m.next_id;
    m.next_id = m
        .next_id
        .checked_add(1)
        .ok_or_else(|| invalid("ID space exhausted"))?;
    Ok(id)
}

#[doc(hidden)]
pub fn add_vertex(m: &mut PolyMesh, p: [f32; 3]) -> Result<VertexId, ModelError> {
    let v = VertexId(alloc(m)?);
    m.vertices.insert(v, p);
    Ok(v)
}

#[doc(hidden)]
pub fn add_face(
    m: &mut PolyMesh,
    vertices: Vec<VertexId>,
    corner_uvs: Vec<[f32; 2]>,
    material: u32,
) -> Result<FaceId, ModelError> {
    let f = FaceId(alloc(m)?);
    m.faces.insert(
        f,
        PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices,
            corner_uvs,
            material,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    Ok(f)
}

#[doc(hidden)]
pub fn rebuild_edges(m: &mut PolyMesh) -> Result<(), ModelError> {
    rebuild_edges_impl(m, false).map(|_| ())
}

#[doc(hidden)]
pub fn rebuild_edges_with_boundary(m: &mut PolyMesh) -> Result<Vec<EdgeId>, ModelError> {
    rebuild_edges_impl(m, true)
}

fn rebuild_edges_impl(m: &mut PolyMesh, collect_boundary: bool) -> Result<Vec<EdgeId>, ModelError> {
    let est_half_edges: usize = m.faces.values().map(|f| f.vertices.len()).sum();
    let mut raw_edges: Vec<[VertexId; 2]> = Vec::with_capacity(est_half_edges);
    for f in m.faces.values() {
        f.for_each_boundary_edge(|e| {
            raw_edges.push(key(e));
        })?;
    }
    raw_edges.sort_unstable();

    let old_map = std::mem::take(&mut m.edges);
    let mut old: Vec<([VertexId; 2], EdgeId, Option<PolyEdge>)> = if old_map.is_empty() {
        Vec::new()
    } else {
        let mut entries: Vec<_> = old_map
            .into_iter()
            .map(|(id, e)| (key(e.vertices), id, Some(e)))
            .collect();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        entries
    };

    let mut old_idx = 0usize;
    let mut boundary = Vec::new();
    let mut i = 0usize;
    while i < raw_edges.len() {
        let vertices = raw_edges[i];
        let mut j = i + 1;
        while j < raw_edges.len() && raw_edges[j] == vertices {
            j += 1;
        }
        let count = j - i;
        while old_idx < old.len() && old[old_idx].0 < vertices {
            old_idx += 1;
        }
        let edge_id = if old_idx < old.len() && old[old_idx].0 == vertices {
            // Preserve BTreeMap::collect semantics: highest EdgeId wins on duplicate keys.
            while old_idx + 1 < old.len() && old[old_idx + 1].0 == vertices {
                old_idx += 1;
            }
            let id = old[old_idx].1;
            let edge = old[old_idx].2.take().unwrap();
            m.edges.insert(id, edge);
            old_idx += 1;
            id
        } else {
            let id = EdgeId(alloc(m)?);
            m.edges.insert(
                id,
                PolyEdge {
                    vertices,
                    seam: false,
                    crease: 0.,
                },
            );
            id
        };
        if collect_boundary && count == 1 {
            boundary.push(edge_id);
        }
        i = j;
    }
    if collect_boundary {
        boundary.sort_unstable();
    }
    Ok(boundary)
}

pub(crate) fn prune(m: &mut PolyMesh) {
    let mut used = crate::fast_hash::set_with_capacity(m.vertices.len());
    for f in m.faces.values() {
        used.extend(f.vertices.iter().copied());
    }
    m.vertices.retain(|v, _| used.contains(v));
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
