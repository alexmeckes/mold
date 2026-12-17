//! Zero-dependency 3MF (3D Manufacturing Format) OPC/PKZIP exporter and verifier.
use crate::{ModelError, PolyMesh, invalid, triangulate, unsupported, validate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const ZIP_LOCAL_HEADER_SIG: u32 = 0x0403_4B50;
const ZIP_CENTRAL_DIR_SIG: u32 = 0x0201_4B50;
const ZIP_EOCD_SIG: u32 = 0x0605_4B50;
const ZIP_VERSION_20: u16 = 20;
const ZIP_METHOD_STORED: u16 = 0;
const ZIP_DOS_DATE_1980_01_01: u16 = 0x0021;

const CONTENT_TYPES_PATH: &str = "[Content_Types].xml";
const RELS_PATH: &str = "_rels/.rels";
const MODEL_PATH: &str = "3D/3dmodel.model";

const CONTENT_TYPES_XML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n",
    "  <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n",
    "  <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n",
    "</Types>\n"
);

const RELS_XML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
    "  <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n",
    "</Relationships>\n"
);

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ThreeMfUnit {
    #[default]
    Millimeter,
    Centimeter,
    Meter,
    Inch,
}

impl ThreeMfUnit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Millimeter => "millimeter",
            Self::Centimeter => "centimeter",
            Self::Meter => "meter",
            Self::Inch => "inch",
        }
    }
}

pub struct ThreeMfPart<'a> {
    pub name: &'a str,
    pub mesh: &'a PolyMesh,
    pub transform: Option<crate::assembly::Frame>,
    pub color: Option<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreeMfSummary {
    pub object_count: usize,
    pub triangle_count: usize,
    pub entry_count: usize,
    pub unit: String,
}

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0u32;
    while i < 256 {
        let mut crc = i;
        let mut bit = 0;
        while bit < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i as usize] = crc;
        i += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        let idx = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

#[inline]
fn normalize_zero(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn format_display_color(rgba: [f32; 4]) -> Result<String, ModelError> {
    if rgba
        .iter()
        .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
    {
        return Err(invalid("3MF color channels must be finite in 0..=1"));
    }
    let [r, g, b, a] = rgba.map(|c| (c * 255.0).round() as u8);
    if a == 255 {
        Ok(format!("#{r:02X}{g:02X}{b:02X}"))
    } else {
        Ok(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
    }
}

fn format_3mf_transform(frame: &crate::assembly::Frame) -> String {
    let r = frame.rotation;
    let t = frame.translation;
    let vals = [
        r[0][0], r[1][0], r[2][0], r[0][1], r[1][1], r[2][1], r[0][2], r[1][2], r[2][2], t[0],
        t[1], t[2],
    ]
    .map(normalize_zero);
    format!(
        "{} {} {} {} {} {} {} {} {} {} {} {}",
        vals[0],
        vals[1],
        vals[2],
        vals[3],
        vals[4],
        vals[5],
        vals[6],
        vals[7],
        vals[8],
        vals[9],
        vals[10],
        vals[11]
    )
}

fn write_object_xml(
    xml: &mut String,
    object_id: usize,
    name: &str,
    mesh: &PolyMesh,
    material_index: Option<usize>,
) -> Result<(), ModelError> {
    validate(mesh)?;
    let tri = triangulate(mesh)?;
    if tri.mesh.triangles.is_empty() {
        return Err(invalid("3MF export requires nonempty part meshes"));
    }
    let escaped = xml_escape(name);
    if let Some(pindex) = material_index {
        let _ = writeln!(
            xml,
            "    <object id=\"{object_id}\" type=\"model\" name=\"{escaped}\" pid=\"1\" pindex=\"{pindex}\">"
        );
    } else {
        let _ = writeln!(
            xml,
            "    <object id=\"{object_id}\" type=\"model\" name=\"{escaped}\">"
        );
    }
    let _ = writeln!(xml, "      <mesh>");
    let _ = writeln!(xml, "        <vertices>");
    for p in &tri.mesh.positions {
        let p = p.map(normalize_zero);
        let _ = writeln!(
            xml,
            "          <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
            p[0], p[1], p[2]
        );
    }
    let _ = writeln!(xml, "        </vertices>");
    let _ = writeln!(xml, "        <triangles>");
    for &[v1, v2, v3] in &tri.mesh.triangles {
        let _ = writeln!(
            xml,
            "          <triangle v1=\"{v1}\" v2=\"{v2}\" v3=\"{v3}\"/>"
        );
    }
    let _ = writeln!(xml, "        </triangles>");
    let _ = writeln!(xml, "      </mesh>");
    let _ = writeln!(xml, "    </object>");
    Ok(())
}

struct ZipEntryMeta<'a> {
    name: &'a [u8],
    crc: u32,
    size: u32,
    local_offset: u32,
}

fn write_stored_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, ModelError> {
    let entry_count = u16::try_from(entries.len())
        .map_err(|_| unsupported("ZIP entry count exceeds u16::MAX"))?;
    let mut out = Vec::new();
    let mut metas = Vec::with_capacity(entries.len());

    for &(name_str, data) in entries {
        let name = name_str.as_bytes();
        let name_len = u16::try_from(name.len())
            .map_err(|_| unsupported("ZIP entry name length exceeds u16::MAX"))?;
        let size = u32::try_from(data.len())
            .map_err(|_| unsupported("ZIP entry payload exceeds u32::MAX"))?;
        let local_offset = u32::try_from(out.len())
            .map_err(|_| unsupported("ZIP local header offset exceeds u32::MAX"))?;
        let crc = crc32(data);

        out.extend_from_slice(&ZIP_LOCAL_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&ZIP_VERSION_20.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&ZIP_METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&ZIP_DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);

        metas.push(ZipEntryMeta {
            name,
            crc,
            size,
            local_offset,
        });
    }

    let cd_offset = u32::try_from(out.len())
        .map_err(|_| unsupported("ZIP central directory offset exceeds u32::MAX"))?;
    for meta in &metas {
        let name_len = meta.name.len() as u16;
        out.extend_from_slice(&ZIP_CENTRAL_DIR_SIG.to_le_bytes());
        out.extend_from_slice(&ZIP_VERSION_20.to_le_bytes());
        out.extend_from_slice(&ZIP_VERSION_20.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&ZIP_METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&ZIP_DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&meta.crc.to_le_bytes());
        out.extend_from_slice(&meta.size.to_le_bytes());
        out.extend_from_slice(&meta.size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&meta.local_offset.to_le_bytes());
        out.extend_from_slice(meta.name);
    }
    let cd_size = u32::try_from(out.len() - cd_offset as usize)
        .map_err(|_| unsupported("ZIP central directory size exceeds u32::MAX"))?;

    out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    Ok(out)
}

fn package_3mf(model_xml: &str) -> Result<Vec<u8>, ModelError> {
    write_stored_zip(&[
        (CONTENT_TYPES_PATH, CONTENT_TYPES_XML.as_bytes()),
        (RELS_PATH, RELS_XML.as_bytes()),
        (MODEL_PATH, model_xml.as_bytes()),
    ])
}

pub fn to_3mf(mesh: &PolyMesh, name: &str, unit: ThreeMfUnit) -> Result<Vec<u8>, ModelError> {
    to_3mf_parts(
        &[ThreeMfPart {
            name,
            mesh,
            transform: None,
            color: None,
        }],
        unit,
    )
}

pub fn to_3mf_parts(parts: &[ThreeMfPart<'_>], unit: ThreeMfUnit) -> Result<Vec<u8>, ModelError> {
    if parts.is_empty() {
        return Err(invalid("3MF export requires at least one part"));
    }

    let mut base_materials: Vec<(String, String)> = Vec::new();
    let mut part_material_indices: Vec<Option<usize>> = Vec::with_capacity(parts.len());
    for part in parts {
        if let Some(frame) = &part.transform {
            frame.validate()?;
        }
        if let Some(rgba) = part.color {
            let hex = format_display_color(rgba)?;
            let idx = base_materials.len();
            let mat_name = if part.name.is_empty() {
                format!("material_{idx}")
            } else {
                part.name.to_string()
            };
            base_materials.push((mat_name, hex));
            part_material_indices.push(Some(idx));
        } else {
            part_material_indices.push(None);
        }
    }

    let mut xml = String::with_capacity(1024);
    let _ = writeln!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        xml,
        "<model unit=\"{}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">",
        unit.as_str()
    );
    let _ = writeln!(xml, "  <metadata name=\"Application\">Mold</metadata>");
    let _ = writeln!(xml, "  <resources>");
    if !base_materials.is_empty() {
        let _ = writeln!(xml, "    <basematerials id=\"1\">");
        for (mat_name, hex) in &base_materials {
            let _ = writeln!(
                xml,
                "      <base name=\"{}\" displaycolor=\"{hex}\"/>",
                xml_escape(mat_name)
            );
        }
        let _ = writeln!(xml, "    </basematerials>");
    }
    for (idx, (part, &mat_idx)) in parts.iter().zip(&part_material_indices).enumerate() {
        let object_id = idx + 2;
        write_object_xml(&mut xml, object_id, part.name, part.mesh, mat_idx)?;
    }
    let _ = writeln!(xml, "  </resources>");
    let _ = writeln!(xml, "  <build>");
    for (idx, part) in parts.iter().enumerate() {
        let object_id = idx + 2;
        if let Some(frame) = &part.transform {
            let _ = writeln!(
                xml,
                "    <item objectid=\"{object_id}\" transform=\"{}\"/>",
                format_3mf_transform(frame)
            );
        } else {
            let _ = writeln!(xml, "    <item objectid=\"{object_id}\"/>");
        }
    }
    let _ = writeln!(xml, "  </build>");
    let _ = writeln!(xml, "</model>");

    package_3mf(&xml)
}

pub fn to_3mf_assembly(
    output: &crate::assembly::Output,
    unit: ThreeMfUnit,
) -> Result<Vec<u8>, ModelError> {
    crate::assembly::validate_output(output)?;

    let mut xml = String::with_capacity(2048);
    let _ = writeln!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        xml,
        "<model unit=\"{}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">",
        unit.as_str()
    );
    let _ = writeln!(xml, "  <metadata name=\"Application\">Mold</metadata>");
    let _ = writeln!(xml, "  <resources>");

    let mut part_ids = BTreeMap::new();
    for (idx, (part_name, resolved)) in output.parts.iter().enumerate() {
        let object_id = idx + 2;
        write_object_xml(&mut xml, object_id, part_name, &resolved.mesh, None)?;
        part_ids.insert(part_name.as_str(), object_id);
    }
    let _ = writeln!(xml, "  </resources>");
    let _ = writeln!(xml, "  <build>");
    for instance in &output.instances {
        let object_id = part_ids
            .get(instance.part.as_str())
            .copied()
            .ok_or_else(|| invalid("assembly instance references unknown part"))?;
        let _ = writeln!(
            xml,
            "    <item objectid=\"{object_id}\" transform=\"{}\"/>",
            format_3mf_transform(&instance.frame)
        );
    }
    let _ = writeln!(xml, "  </build>");
    let _ = writeln!(xml, "</model>");

    package_3mf(&xml)
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, ModelError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| invalid("unexpected end of ZIP archive"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, ModelError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| invalid("unexpected end of ZIP archive"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_stored_zip(bytes: &[u8]) -> Result<BTreeMap<String, &[u8]>, ModelError> {
    if bytes.len() < 22 {
        return Err(invalid("3MF ZIP archive shorter than EOCD record"));
    }
    let min_eocd = bytes.len().saturating_sub(22 + usize::from(u16::MAX));
    let mut eocd_pos = None;
    for pos in (min_eocd..=bytes.len() - 22).rev() {
        if read_u32_le(bytes, pos)? == ZIP_EOCD_SIG {
            let comment_len = usize::from(read_u16_le(bytes, pos + 20)?);
            if pos + 22 + comment_len == bytes.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos.ok_or_else(|| invalid("missing ZIP End of Central Directory"))?;

    let disk_num = read_u16_le(bytes, eocd_pos + 4)?;
    let cd_disk = read_u16_le(bytes, eocd_pos + 6)?;
    let entries_on_disk = read_u16_le(bytes, eocd_pos + 8)?;
    let total_entries = read_u16_le(bytes, eocd_pos + 10)?;
    let cd_size = read_u32_le(bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_u32_le(bytes, eocd_pos + 16)? as usize;

    if disk_num != 0 || cd_disk != 0 || entries_on_disk != total_entries {
        return Err(invalid("multi-disk ZIP archives are not supported"));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| invalid("ZIP central directory range overflow"))?;
    if cd_end > eocd_pos {
        return Err(invalid("ZIP central directory extends past EOCD"));
    }

    let mut entries = BTreeMap::new();
    let mut cursor = cd_offset;
    for _ in 0..total_entries {
        if cursor.checked_add(46).is_none_or(|end| end > cd_end) {
            return Err(invalid("truncated ZIP central directory header"));
        }
        if read_u32_le(bytes, cursor)? != ZIP_CENTRAL_DIR_SIG {
            return Err(invalid("invalid ZIP central directory signature"));
        }
        let method = read_u16_le(bytes, cursor + 10)?;
        if method != ZIP_METHOD_STORED {
            return Err(unsupported(
                "3MF verifier supports stored (uncompressed) ZIP entries only",
            ));
        }
        let cd_crc = read_u32_le(bytes, cursor + 16)?;
        let comp_size = read_u32_le(bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32_le(bytes, cursor + 24)? as usize;
        if comp_size != uncomp_size {
            return Err(invalid(
                "stored ZIP entry compressed and uncompressed sizes differ",
            ));
        }
        let name_len = usize::from(read_u16_le(bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(bytes, cursor + 32)?);
        let local_offset = read_u32_le(bytes, cursor + 42)? as usize;

        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| invalid("ZIP central directory filename overflow"))?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| invalid("ZIP central directory record overflow"))?;
        if next_cursor > cd_end {
            return Err(invalid("ZIP central directory entry exceeds bounds"));
        }
        let name_bytes = &bytes[name_start..name_end];
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| invalid("ZIP entry filename is not valid UTF-8"))?
            .to_string();
        cursor = next_cursor;

        // Verify local file header and stored payload CRC-32.
        if local_offset
            .checked_add(30)
            .is_none_or(|end| end > bytes.len())
        {
            return Err(invalid("truncated ZIP local file header"));
        }
        if read_u32_le(bytes, local_offset)? != ZIP_LOCAL_HEADER_SIG {
            return Err(invalid("invalid ZIP local file header signature"));
        }
        let local_method = read_u16_le(bytes, local_offset + 8)?;
        let local_crc = read_u32_le(bytes, local_offset + 14)?;
        let local_comp = read_u32_le(bytes, local_offset + 18)? as usize;
        let local_uncomp = read_u32_le(bytes, local_offset + 22)? as usize;
        let local_name_len = usize::from(read_u16_le(bytes, local_offset + 26)?);
        let local_extra_len = usize::from(read_u16_le(bytes, local_offset + 28)?);

        if local_method != ZIP_METHOD_STORED
            || local_crc != cd_crc
            || local_comp != comp_size
            || local_uncomp != uncomp_size
        {
            return Err(invalid(
                "ZIP local header metadata disagrees with central directory",
            ));
        }
        let local_name_start = local_offset + 30;
        let local_name_end = local_name_start
            .checked_add(local_name_len)
            .ok_or_else(|| invalid("ZIP local filename overflow"))?;
        let data_start = local_name_end
            .checked_add(local_extra_len)
            .ok_or_else(|| invalid("ZIP local extra field overflow"))?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| invalid("ZIP payload range overflow"))?;
        if data_end > cd_offset {
            return Err(invalid("ZIP entry payload extends into central directory"));
        }
        if &bytes[local_name_start..local_name_end] != name_bytes {
            return Err(invalid(
                "ZIP local filename disagrees with central directory",
            ));
        }
        let payload = &bytes[data_start..data_end];
        if crc32(payload) != cd_crc {
            return Err(invalid(format!("ZIP CRC-32 mismatch for entry {name:?}")));
        }
        if entries.insert(name, payload).is_some() {
            return Err(invalid("duplicate ZIP entry filename"));
        }
    }
    if cursor != cd_end {
        return Err(invalid(
            "ZIP central directory trailing bytes do not match entry count",
        ));
    }
    Ok(entries)
}

fn extract_xml_attr(attrs: &str, attr_name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let name_bytes = attr_name.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &bytes[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            break;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            break;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = &attrs[val_start..i];
        i += 1;
        if key == name_bytes {
            return Some(val.to_string());
        }
    }
    None
}

pub fn verify_3mf(bytes: &[u8]) -> Result<ThreeMfSummary, ModelError> {
    let entries = read_stored_zip(bytes)?;
    if !entries.contains_key(CONTENT_TYPES_PATH)
        || !entries.contains_key(RELS_PATH)
        || !entries.contains_key(MODEL_PATH)
    {
        return Err(invalid(
            "3MF archive must contain [Content_Types].xml, _rels/.rels, and 3D/3dmodel.model",
        ));
    }
    let model_bytes = entries[MODEL_PATH];
    let xml = std::str::from_utf8(model_bytes)
        .map_err(|_| invalid("3D/3dmodel.model is not valid UTF-8"))?;

    let mut unit: Option<String> = None;
    let mut object_count = 0usize;
    let mut triangle_count = 0usize;
    let mut saw_closing_model = false;

    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        if let Some(after_comment) = rest.strip_prefix("!--") {
            let end = after_comment
                .find("-->")
                .ok_or_else(|| invalid("unterminated XML comment in 3D/3dmodel.model"))?;
            rest = &after_comment[end + 3..];
            continue;
        }
        let gt = rest
            .find('>')
            .ok_or_else(|| invalid("unterminated XML tag in 3D/3dmodel.model"))?;
        let tag = rest[..gt].trim();
        rest = &rest[gt + 1..];

        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(closing) = tag.strip_prefix('/') {
            if closing.trim() == "model" {
                saw_closing_model = true;
            }
            continue;
        }
        let body = tag.strip_suffix('/').unwrap_or(tag).trim();
        let name_end = body
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(body.len());
        let tag_name = &body[..name_end];
        let attrs = &body[name_end..];
        match tag_name {
            "model" => {
                unit = extract_xml_attr(attrs, "unit");
            }
            "object" => {
                object_count += 1;
            }
            "triangle" => {
                triangle_count += 1;
            }
            _ => {}
        }
    }

    let unit = unit
        .filter(|u| !u.is_empty())
        .ok_or_else(|| invalid("3D/3dmodel.model missing <model unit=...> attribute"))?;
    if !saw_closing_model || object_count == 0 || triangle_count == 0 {
        return Err(invalid(
            "3D/3dmodel.model missing closing </model> or geometry elements",
        ));
    }

    Ok(ThreeMfSummary {
        object_count,
        triangle_count,
        entry_count: entries.len(),
        unit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::{self, Frame, ResolvedInstance, ResolvedPart};
    use crate::{Primitive, primitive_mesh, rebuild_edges};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        primitive_mesh(&mut mesh, &Primitive::Box { size }).unwrap();
        rebuild_edges(&mut mesh).unwrap();
        mesh
    }

    #[test]
    fn crc32_matches_ieee_test_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn single_mesh_3mf_roundtrip_and_crc_tamper_detection() {
        let mesh = make_box([2.0, 2.0, 2.0]);
        let bytes = to_3mf(&mesh, "Bracket <A&B>", ThreeMfUnit::Millimeter).unwrap();

        let summary = verify_3mf(&bytes).unwrap();
        assert_eq!(
            summary,
            ThreeMfSummary {
                object_count: 1,
                triangle_count: 12,
                entry_count: 3,
                unit: "millimeter".to_string(),
            }
        );

        let entries = read_stored_zip(&bytes).unwrap();
        let model_xml = std::str::from_utf8(entries[MODEL_PATH]).unwrap();
        assert!(model_xml.contains("name=\"Bracket &lt;A&amp;B&gt;\""));
        assert!(model_xml.contains("<item objectid=\"2\"/>"));

        // Flip a single byte inside the stored model XML payload and verify CRC failure.
        let mut tampered = bytes.clone();
        let needle = b"Bracket";
        let pos = tampered
            .windows(needle.len())
            .position(|w| w == needle)
            .unwrap();
        tampered[pos] ^= 0x01;
        assert!(verify_3mf(&tampered).is_err());
    }

    #[test]
    fn multi_part_colored_and_transformed_3mf_emits_materials_and_row_vector_matrix() {
        let a = make_box([1.0, 1.0, 1.0]);
        let b = make_box([2.0, 1.0, 1.0]);
        // 90-degree CCW rotation around Z: [x, y, z] -> [-y, x, z], translated by [10, 20, 30].
        let frame = Frame {
            translation: [10.0, 20.0, 30.0],
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        };
        let bytes = to_3mf_parts(
            &[
                ThreeMfPart {
                    name: "housing",
                    mesh: &a,
                    transform: None,
                    color: Some([1.0, 0.5, 0.0, 1.0]),
                },
                ThreeMfPart {
                    name: "cap",
                    mesh: &b,
                    transform: Some(frame),
                    color: Some([0.0, 0.25, 1.0, 0.5]),
                },
            ],
            ThreeMfUnit::Centimeter,
        )
        .unwrap();

        let summary = verify_3mf(&bytes).unwrap();
        assert_eq!(summary.object_count, 2);
        assert_eq!(summary.triangle_count, 24);
        assert_eq!(summary.entry_count, 3);
        assert_eq!(summary.unit, "centimeter");

        let entries = read_stored_zip(&bytes).unwrap();
        let xml = std::str::from_utf8(entries[MODEL_PATH]).unwrap();
        assert!(xml.contains("<basematerials id=\"1\">"));
        assert!(xml.contains("displaycolor=\"#FF8000\""));
        assert!(xml.contains("displaycolor=\"#0040FF80\""));
        assert!(xml.contains("id=\"2\" type=\"model\" name=\"housing\" pid=\"1\" pindex=\"0\""));
        assert!(xml.contains("id=\"3\" type=\"model\" name=\"cap\" pid=\"1\" pindex=\"1\""));
        assert!(xml.contains("transform=\"0 1 0 -1 0 0 0 0 1 10 20 30\""));
    }

    #[test]
    fn assembly_3mf_instances_share_unique_objects() {
        let base_mesh = make_box([4.0, 4.0, 1.0]);
        let peg_mesh = make_box([0.5, 0.5, 2.0]);
        let mut parts = BTreeMap::new();
        parts.insert(
            "base".to_string(),
            ResolvedPart {
                mesh: base_mesh,
                pivot: [0.0; 3],
                sockets: BTreeMap::new(),
            },
        );
        parts.insert(
            "peg".to_string(),
            ResolvedPart {
                mesh: peg_mesh,
                pivot: [0.0; 3],
                sockets: BTreeMap::new(),
            },
        );
        let output = assembly::Output {
            parts,
            instances: vec![
                ResolvedInstance {
                    name: "base_0".to_string(),
                    part: "base".to_string(),
                    frame: Frame::default(),
                },
                ResolvedInstance {
                    name: "peg_left".to_string(),
                    part: "peg".to_string(),
                    frame: Frame {
                        translation: [-1.0, 0.0, 1.5],
                        rotation: Frame::default().rotation,
                    },
                },
                ResolvedInstance {
                    name: "peg_right".to_string(),
                    part: "peg".to_string(),
                    frame: Frame {
                        translation: [1.0, 0.0, 1.5],
                        rotation: Frame::default().rotation,
                    },
                },
            ],
        };

        let bytes = to_3mf_assembly(&output, ThreeMfUnit::Inch).unwrap();
        let summary = verify_3mf(&bytes).unwrap();
        assert_eq!(summary.object_count, 2);
        assert_eq!(summary.triangle_count, 24);
        assert_eq!(summary.entry_count, 3);
        assert_eq!(summary.unit, "inch");

        let entries = read_stored_zip(&bytes).unwrap();
        let xml = std::str::from_utf8(entries[MODEL_PATH]).unwrap();
        assert_eq!(xml.matches("<object ").count(), 2);
        assert_eq!(xml.matches("<item ").count(), 3);
        assert!(xml.contains("objectid=\"3\" transform=\"1 0 0 0 1 0 0 0 1 -1 0 1.5\""));
        assert!(xml.contains("objectid=\"3\" transform=\"1 0 0 0 1 0 0 0 1 1 0 1.5\""));
    }
}
