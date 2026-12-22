//! Transactional game/character asset state stored inside `mesh_document::Content`.
//!
//! Snapshotted atomically with every document revision so `undo`, `redo`, `prepare`/`commit`/`discard`,
//! JSON checkpoints, and `GEOMBIN1` binary checkpoints preserve materials, embedded PNG textures,
//! LODs, collision hulls, high-poly baking sources, character rigs/clips/morphs, ragdolls, and sockets.
use mesh_model::{PolyMesh, character_skin, game::export::Material, moldpack::PackSocket};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A generated LOD mesh cached transactionally on a document revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentLod {
    pub level: usize,
    pub target_triangles: usize,
    pub actual_triangles: usize,
    pub mesh: PolyMesh,
    pub max_distance_error: f32,
    pub max_normal_error_deg: f32,
    pub source_revision: u64,
}

/// A fitted physics collision hull cached transactionally on a document revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentCollider {
    pub name: String,
    pub kind: String,
    pub mesh: PolyMesh,
    pub bounds: ([f32; 3], [f32; 3]),
    pub source_revision: u64,
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct SocketSchema {
    name: String,
    bone_index: u32,
    bone_name: String,
    local_translation: [f32; 3],
    local_rotation_quat: [f32; 4],
}

/// Complete transactional game/character asset state paired with a document's geometry revision.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameAssetState {
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "u32_key_map"
    )]
    #[schemars(with = "BTreeMap<String, Material>")]
    pub materials: BTreeMap<u32, Material>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub material_names: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lods: Vec<DocumentLod>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colliders: Vec<DocumentCollider>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "b64_blob_map"
    )]
    #[schemars(with = "BTreeMap<String, String>")]
    pub embedded_textures: BTreeMap<String, Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_poly_source: Option<PolyMesh>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_skin: Option<character_skin::Definition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_ragdoll: Option<character_skin::RagdollSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<SocketSchema>")]
    pub character_sockets: Vec<PackSocket>,
}

impl GameAssetState {
    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
            && self.material_names.is_empty()
            && self.lods.is_empty()
            && self.colliders.is_empty()
            && self.embedded_textures.is_empty()
            && self.high_poly_source.is_none()
            && self.character_skin.is_none()
            && self.character_ragdoll.is_none()
            && self.character_sockets.is_empty()
    }

    pub fn clear(&mut self) {
        self.materials.clear();
        self.material_names.clear();
        self.lods.clear();
        self.colliders.clear();
        self.embedded_textures.clear();
        self.high_poly_source = None;
        self.character_skin = None;
        self.character_ragdoll = None;
        self.character_sockets.clear();
    }

    /// Exact bit-level equality used by binary checkpoint deduplication.
    pub(crate) fn bit_eq(&self, other: &Self) -> bool {
        if self.is_empty() && other.is_empty() {
            return true;
        }
        if self != other {
            return false;
        }
        // `PartialEq` treats `-0.0 == 0.0`; compare serialized JSON / float bits when non-empty.
        serde_json::to_vec(self).ok() == serde_json::to_vec(other).ok()
    }
}

mod b64_blob_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
    use std::collections::BTreeMap;

    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn encode(input: &[u8]) -> String {
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        let (chunks, rem) = input.as_chunks::<3>();
        for c in chunks {
            let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
            out.push(TABLE[(n & 0x3f) as usize] as char);
        }
        if rem.len() == 1 {
            let n = u32::from(rem[0]) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push('=');
            out.push('=');
        } else if rem.len() == 2 {
            let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
            out.push('=');
        }
        out
    }

    fn decode_val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    fn decode(input: &str) -> std::result::Result<Vec<u8>, &'static str> {
        let bytes = input.as_bytes();
        if !bytes.len().is_multiple_of(4) {
            return Err("invalid base64 length");
        }
        let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
        for chunk in bytes.as_chunks::<4>().0 {
            let a = decode_val(chunk[0]).ok_or("invalid base64 character")?;
            let b = decode_val(chunk[1]).ok_or("invalid base64 character")?;
            out.push((a << 2) | (b >> 4));
            if chunk[2] == b'=' {
                if chunk[3] != b'=' {
                    return Err("invalid base64 padding");
                }
                continue;
            }
            let c = decode_val(chunk[2]).ok_or("invalid base64 character")?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] == b'=' {
                continue;
            }
            let d = decode_val(chunk[3]).ok_or("invalid base64 character")?;
            out.push((c << 6) | d);
        }
        Ok(out)
    }

    pub(super) fn serialize<S>(
        map: &BTreeMap<String, Vec<u8>>,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let encoded: BTreeMap<&str, String> =
            map.iter().map(|(k, v)| (k.as_str(), encode(v))).collect();
        encoded.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D>(
        deserializer: D,
    ) -> std::result::Result<BTreeMap<String, Vec<u8>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = BTreeMap::<String, String>::deserialize(deserializer)?;
        let mut out = BTreeMap::new();
        for (k, v) in encoded {
            let bytes = decode(&v).map_err(D::Error::custom)?;
            out.insert(k, bytes);
        }
        Ok(out)
    }
}

pub(crate) mod u32_key_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
    use std::collections::BTreeMap;

    pub(crate) fn serialize<S, V>(
        map: &BTreeMap<u32, V>,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        let encoded: BTreeMap<String, &V> = map.iter().map(|(&k, v)| (k.to_string(), v)).collect();
        encoded.serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D, V>(
        deserializer: D,
    ) -> std::result::Result<BTreeMap<u32, V>, D::Error>
    where
        D: Deserializer<'de>,
        V: Deserialize<'de>,
    {
        let encoded = BTreeMap::<String, V>::deserialize(deserializer)?;
        let mut out = BTreeMap::new();
        for (k, v) in encoded {
            let slot = k
                .parse::<u32>()
                .map_err(|_| D::Error::custom(format!("invalid u32 map key {k:?}")))?;
            out.insert(slot, v);
        }
        Ok(out)
    }
}
