//! Zero-DOM byte-exact streaming JSON serialization compatible with `serde_json::Value`.
use mesh_model::{
    EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, PolyMesh, QuadDiagonal, Triangulation,
    VertexId, game, precise::PreciseMeshV1,
};
use serde::{
    Serialize, Serializer,
    ser::{
        SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
        SerializeTupleStruct, SerializeTupleVariant,
    },
};
use std::{cmp::Ordering, collections::BTreeMap, fmt, io};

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

/// Compare two `u64` values in canonical unsigned decimal lexicographic order without allocation.
#[inline]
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

struct ValueCompat<'a, T: ?Sized>(&'a T);

impl<T: Serialize + ?Sized> Serialize for ValueCompat<'_, T> {
    #[inline]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(ValueCompatSerializer(serializer))
    }
}

/// Serializer adapter matching `serde_json::Value`'s wire encoding:
/// widens `f32` to `f64::from(v)` while keeping `u64`/`i64`/`f64` lossless.
pub(crate) struct ValueCompatSerializer<S>(pub(crate) S);

pub(crate) struct ValueCompatCompound<C>(C);

impl<C: SerializeSeq> SerializeSeq for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_element(&ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeTuple> SerializeTuple for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_element(&ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeTupleStruct> SerializeTupleStruct for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_field(&ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeTupleVariant> SerializeTupleVariant for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_field(&ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeMap> SerializeMap for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.0.serialize_key(&ValueCompat(key))
    }
    #[inline]
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_value(&ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeStruct> SerializeStruct for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.0.serialize_field(key, &ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<C: SerializeStructVariant> SerializeStructVariant for ValueCompatCompound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.0.serialize_field(key, &ValueCompat(value))
    }
    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<S: Serializer> Serializer for ValueCompatSerializer<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = ValueCompatCompound<S::SerializeSeq>;
    type SerializeTuple = ValueCompatCompound<S::SerializeTuple>;
    type SerializeTupleStruct = ValueCompatCompound<S::SerializeTupleStruct>;
    type SerializeTupleVariant = ValueCompatCompound<S::SerializeTupleVariant>;
    type SerializeMap = ValueCompatCompound<S::SerializeMap>;
    type SerializeStruct = ValueCompatCompound<S::SerializeStruct>;
    type SerializeStructVariant = ValueCompatCompound<S::SerializeStructVariant>;

    #[inline]
    fn serialize_bool(self, v: bool) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_bool(v)
    }
    #[inline]
    fn serialize_i8(self, v: i8) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_i8(v)
    }
    #[inline]
    fn serialize_i16(self, v: i16) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_i16(v)
    }
    #[inline]
    fn serialize_i32(self, v: i32) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_i32(v)
    }
    #[inline]
    fn serialize_i64(self, v: i64) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_i64(v)
    }
    #[inline]
    fn serialize_i128(self, v: i128) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_i128(v)
    }
    #[inline]
    fn serialize_u8(self, v: u8) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_u8(v)
    }
    #[inline]
    fn serialize_u16(self, v: u16) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_u16(v)
    }
    #[inline]
    fn serialize_u32(self, v: u32) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_u32(v)
    }
    #[inline]
    fn serialize_u64(self, v: u64) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_u64(v)
    }
    #[inline]
    fn serialize_u128(self, v: u128) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_u128(v)
    }
    #[inline]
    fn serialize_f32(self, v: f32) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_f64(f64::from(v))
    }
    #[inline]
    fn serialize_f64(self, v: f64) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_f64(v)
    }
    #[inline]
    fn serialize_char(self, v: char) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_char(v)
    }
    #[inline]
    fn serialize_str(self, v: &str) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_str(v)
    }
    #[inline]
    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_bytes(v)
    }
    #[inline]
    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_none()
    }
    #[inline]
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_some(&ValueCompat(value))
    }
    #[inline]
    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit()
    }
    #[inline]
    fn serialize_unit_struct(self, name: &'static str) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit_struct(name)
    }
    #[inline]
    fn serialize_unit_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit_variant(name, variant_index, variant)
    }
    #[inline]
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_newtype_struct(name, &ValueCompat(value))
    }
    #[inline]
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        self.0
            .serialize_newtype_variant(name, variant_index, variant, &ValueCompat(value))
    }
    #[inline]
    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_seq(len)?))
    }
    #[inline]
    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_tuple(len)?))
    }
    #[inline]
    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Ok(ValueCompatCompound(
            self.0.serialize_tuple_struct(name, len)?,
        ))
    }
    #[inline]
    fn serialize_tuple_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_tuple_variant(
            name,
            variant_index,
            variant,
            len,
        )?))
    }
    #[inline]
    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_map(len)?))
    }
    #[inline]
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_struct(name, len)?))
    }
    #[inline]
    fn serialize_struct_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Ok(ValueCompatCompound(self.0.serialize_struct_variant(
            name,
            variant_index,
            variant,
            len,
        )?))
    }
    #[inline]
    fn collect_str<T: fmt::Display + ?Sized>(self, value: &T) -> Result<Self::Ok, Self::Error> {
        self.0.collect_str(value)
    }
    #[inline]
    fn is_human_readable(&self) -> bool {
        self.0.is_human_readable()
    }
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

struct StreamIdMap<'a, K, V, F> {
    map: &'a BTreeMap<K, V>,
    wrap: F,
}

impl<'a, K, V, F, W> Serialize for StreamIdMap<'a, K, V, F>
where
    K: IdKey,
    F: Fn(&'a V) -> W,
    W: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let len = self.map.len();
        let mut out = serializer.serialize_map(Some(len))?;
        if len == 0 {
            return out.end();
        }
        // When all keys share the same decimal digit count, ascending u64 order
        // is already identical to decimal-lexicographic string order (0 allocations!).
        let first_id = self.map.first_key_value().unwrap().0.as_u64();
        let last_id = self.map.last_key_value().unwrap().0.as_u64();
        if first_id.checked_ilog10().unwrap_or(0) == last_id.checked_ilog10().unwrap_or(0) {
            for (k, v) in self.map {
                out.serialize_entry(&k.as_u64(), &(self.wrap)(v))?;
            }
            return out.end();
        }
        let mut entries: Vec<(u64, &'a V)> = Vec::with_capacity(len);
        for (k, v) in self.map {
            entries.push((k.as_u64(), v));
        }
        entries.sort_unstable_by(|a, b| cmp_u64_decimal_lex(a.0, b.0));
        for (k, v) in entries {
            out.serialize_entry(&k, &(self.wrap)(v))?;
        }
        out.end()
    }
}

pub(crate) struct StreamPolyEdge<'a>(pub(crate) &'a PolyEdge);

impl Serialize for StreamPolyEdge<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let PolyEdge {
            vertices,
            seam,
            crease,
        } = self.0;
        let mut s = serializer.serialize_struct("PolyEdge", 3)?;
        s.serialize_field("crease", crease)?;
        s.serialize_field("seam", seam)?;
        s.serialize_field("vertices", vertices)?;
        s.end()
    }
}

pub(crate) struct StreamPolyFace<'a>(pub(crate) &'a PolyFace);

impl Serialize for StreamPolyFace<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let PolyFace {
            quad_diagonal,
            shading,
            vertices,
            corner_uvs,
            material,
            hole_starts,
            hole_names,
        } = self.0;
        let mut count = 3;
        if !hole_names.is_empty() {
            count += 1;
        }
        if !hole_starts.is_empty() {
            count += 1;
        }
        if quad_diagonal.is_some() {
            count += 1;
        }
        if !shading.is_flat() {
            count += 1;
        }
        let mut s = serializer.serialize_struct("PolyFace", count)?;
        s.serialize_field("corner_uvs", corner_uvs)?;
        if !hole_names.is_empty() {
            s.serialize_field("hole_names", hole_names)?;
        }
        if !hole_starts.is_empty() {
            s.serialize_field("hole_starts", hole_starts)?;
        }
        s.serialize_field("material", material)?;
        if let Some(diag) = quad_diagonal {
            let diag: &QuadDiagonal = diag;
            s.serialize_field("quad_diagonal", diag)?;
        }
        if !shading.is_flat() {
            let shading: &FaceShading = shading;
            s.serialize_field("shading", shading)?;
        }
        s.serialize_field("vertices", vertices)?;
        s.end()
    }
}

pub(crate) struct StreamGameAttributes<'a>(pub(crate) &'a game::Attributes);

impl Serialize for StreamGameAttributes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let game::Attributes { colors, uv1 } = self.0;
        let count = usize::from(!colors.is_empty()) + usize::from(!uv1.is_empty());
        let mut s = serializer.serialize_struct("Attributes", count)?;
        if !colors.is_empty() {
            s.serialize_field(
                "colors",
                &StreamIdMap {
                    map: colors,
                    wrap: |v| v,
                },
            )?;
        }
        if !uv1.is_empty() {
            s.serialize_field(
                "uv1",
                &StreamIdMap {
                    map: uv1,
                    wrap: |v| v,
                },
            )?;
        }
        s.end()
    }
}

pub(crate) struct StreamPolyMesh<'a>(pub(crate) &'a PolyMesh);

impl Serialize for StreamPolyMesh<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let PolyMesh {
            game_attributes,
            vertices,
            faces,
            edges,
            next_id,
        } = self.0;
        let has_attrs = !game_attributes.is_empty();
        let mut s = serializer.serialize_struct("PolyMesh", 4 + usize::from(has_attrs))?;
        s.serialize_field(
            "edges",
            &StreamIdMap {
                map: edges,
                wrap: StreamPolyEdge,
            },
        )?;
        s.serialize_field(
            "faces",
            &StreamIdMap {
                map: faces,
                wrap: StreamPolyFace,
            },
        )?;
        if has_attrs {
            s.serialize_field("game_attributes", &StreamGameAttributes(game_attributes))?;
        }
        s.serialize_field("next_id", next_id)?;
        s.serialize_field(
            "vertices",
            &StreamIdMap {
                map: vertices,
                wrap: |v| v,
            },
        )?;
        s.end()
    }
}

pub(crate) struct StreamPreciseMesh<'a>(pub(crate) &'a PreciseMeshV1);

impl Serialize for StreamPreciseMesh<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let PreciseMeshV1 {
            game_attributes,
            vertices,
            faces,
            edges,
            next_id,
        } = self.0;
        let has_attrs = !game_attributes.is_empty();
        let mut s = serializer.serialize_struct("PreciseMeshV1", 4 + usize::from(has_attrs))?;
        s.serialize_field(
            "edges",
            &StreamIdMap {
                map: edges,
                wrap: StreamPolyEdge,
            },
        )?;
        s.serialize_field(
            "faces",
            &StreamIdMap {
                map: faces,
                wrap: StreamPolyFace,
            },
        )?;
        if has_attrs {
            s.serialize_field("game_attributes", &StreamGameAttributes(game_attributes))?;
        }
        s.serialize_field("next_id", next_id)?;
        s.serialize_field(
            "vertices",
            &StreamIdMap {
                map: vertices,
                wrap: |v| v,
            },
        )?;
        s.end()
    }
}

struct StreamPartTriangulation<'a>(&'a Triangulation);

impl Serialize for StreamPartTriangulation<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("PartTriangulation", 3)?;
        s.serialize_field("positions", &self.0.mesh.positions)?;
        s.serialize_field("triangle_faces", &self.0.triangle_faces)?;
        s.serialize_field("triangles", &self.0.mesh.triangles)?;
        s.end()
    }
}

struct StreamAssetGetMeshResult<'a> {
    asset_id: &'a str,
    document_id: &'a str,
    mesh: StreamPolyMesh<'a>,
    part: &'a str,
    part_revision: u64,
    revision: u64,
    triangulation: StreamPartTriangulation<'a>,
}

impl Serialize for StreamAssetGetMeshResult<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("MeshResult", 7)?;
        s.serialize_field("asset_id", self.asset_id)?;
        s.serialize_field("document_id", self.document_id)?;
        s.serialize_field("mesh", &self.mesh)?;
        s.serialize_field("part", self.part)?;
        s.serialize_field("part_revision", &self.part_revision)?;
        s.serialize_field("revision", &self.revision)?;
        s.serialize_field("triangulation", &self.triangulation)?;
        s.end()
    }
}

/// Stream a `Value`-compatible JSON value directly to `out` without building a DOM.
pub(crate) fn to_writer_value_compat<W: io::Write, T: Serialize + ?Sized>(
    out: W,
    value: &T,
) -> serde_json::Result<()> {
    let mut ser = serde_json::Serializer::new(out);
    value.serialize(ValueCompatSerializer(&mut ser))
}

pub(crate) fn write_get_mesh_response(
    out: &mut impl io::Write,
    mesh: &PolyMesh,
) -> crate::Result<()> {
    out.write_all(b"{\"ok\":true,\"result\":{\"mesh\":")?;
    to_writer_value_compat(&mut *out, &StreamPolyMesh(mesh))?;
    out.write_all(b"}}\n")?;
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
    out.write_all(b"{\"ok\":true,\"result\":")?;
    to_writer_value_compat(
        &mut *out,
        &StreamAssetGetMeshResult {
            asset_id,
            document_id,
            mesh: StreamPolyMesh(mesh),
            part,
            part_revision,
            revision,
            triangulation: StreamPartTriangulation(triangulation),
        },
    )?;
    out.write_all(b"}\n")?;
    Ok(())
}

pub(crate) fn write_precise_get_mesh_response(
    out: &mut impl io::Write,
    mesh: &PreciseMeshV1,
    revision: u64,
) -> crate::Result<()> {
    out.write_all(b"{\"ok\":true,\"result\":{\"geometry\":\"precise_polygon_mesh_v1\",\"mesh\":")?;
    to_writer_value_compat(&mut *out, &StreamPreciseMesh(mesh))?;
    writeln!(out, ",\"revision\":{revision}}}}}")?;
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
            [3.141_592_7_f32, -2.718_281_7_f32, 0.0_f32],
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
