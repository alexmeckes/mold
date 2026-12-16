//! Bounded isolated-profile revolutions. CPU plans IDs and affine rotations;
//! actual positions remain GPU recipe outputs, including non-axis vertices.
use super::*;
use num_bigint::BigInt;
use std::collections::{HashMap, HashSet};
pub(crate) struct RevolveOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
}
fn exact(v: f32) -> BigInt {
    let b = v.to_bits();
    let exponent = (b >> 23) & 255;
    let mantissa = b & 0x7fffff;
    let n = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | 0x800000) << ((exponent - 1) as usize)
    };
    if b >> 31 != 0 { -n } else { n }
}
fn on_axis(p: [f32; 3], origin: [f32; 3], direction: [f32; 3]) -> bool {
    let a = std::array::from_fn::<_, 3, _>(|i| exact(p[i]) - exact(origin[i]));
    let d = direction.map(exact);
    [
        &a[1] * &d[2] - &a[2] * &d[1],
        &a[2] * &d[0] - &a[0] * &d[2],
        &a[0] * &d[1] - &a[1] * &d[0],
    ]
    .iter()
    .all(|x| *x == BigInt::from(0))
}
fn rotation(
    axis: [f64; 3],
    angle: f64,
    origin: [f64; 3],
) -> Result<([[f32; 3]; 3], [f32; 3]), ModelError> {
    let c = angle.cos();
    let s = angle.sin();
    let q = 1. - c;
    let [x, y, z] = axis;
    let matrix = [
        [c + x * x * q, x * y * q - z * s, x * z * q + y * s],
        [y * x * q + z * s, c + y * y * q, y * z * q - x * s],
        [z * x * q - y * s, z * y * q + x * s, c + z * z * q],
    ]
    .map(|r| r.map(|v| v as f32));
    let offset = std::array::from_fn(|i| {
        let xy = f64::from(matrix[i][0]) * origin[0] + f64::from(matrix[i][1]) * origin[1];
        (origin[i] - (xy + f64::from(matrix[i][2]) * origin[2])) as f32
    });
    if matrix
        .iter()
        .flatten()
        .chain(&offset)
        .any(|v| !v.is_finite())
    {
        return Err(unsupported(
            "axis rotation is not representable as finite f32 affine recipes",
        ));
    }
    Ok((matrix, offset))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    origin: [f32; 3],
    direction: [f32; 3],
    angle: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RevolveOutput, ModelError> {
    if origin.iter().chain(&direction).any(|v| !v.is_finite())
        || !angle.is_finite()
        || angle <= 0.
        || angle > 360.
        || !(3..=64).contains(&segments)
        || angle / f32::from(segments as u16) >= 180.
    {
        return Err(unsupported(
            "revolve requires finite axis, angle in (0,360], 3..64 segments and angular steps below 180 degrees",
        ));
    }
    let axis = direction.map(f64::from);
    let length = dot(axis, axis).sqrt();
    if length == 0. {
        return Err(invalid("revolve axis direction must be nonzero"));
    }
    let axis = axis.map(|v| v / length);
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing revolve profile face"))?;
    if !sf.hole_starts.is_empty() {
        return Err(unsupported(
            "revolve currently supports one boundary without holes",
        ));
    }
    let selected = sf.vertices.iter().copied().collect::<HashSet<_>>();
    if source
        .faces
        .iter()
        .any(|(&id, f)| id != face && f.vertices.iter().any(|v| selected.contains(v)))
    {
        return Err(unsupported("revolve requires an isolated profile face"));
    }
    let base = source.vertices[&sf.vertices[0]];
    let mut normal = [0.; 3];
    for pair in sf.vertices[1..].windows(2) {
        let n = cross(
            sub(source.vertices[&pair[0]], base),
            sub(source.vertices[&pair[1]], base),
        );
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let normal_length = dot(normal, normal).sqrt();
    let normal = normal.map(|v| v / normal_length);
    let extent = sf
        .vertices
        .iter()
        .map(|v| dot(sub(source.vertices[v], base), sub(source.vertices[v], base)).sqrt())
        .fold(0., f64::max)
        .max(1e-20);
    if dot(normal, axis).abs() > 1e-5 || dot(sub(origin, base), normal).abs() > extent * 1e-5 {
        return Err(unsupported(
            "revolve axis must lie in the profile plane within relative 1e-5 tolerance",
        ));
    }
    let poles = sf
        .vertices
        .iter()
        .map(|v| on_axis(source.vertices[v], origin, direction))
        .collect::<Vec<_>>();
    let pole_count = poles.iter().filter(|&&v| v).count();
    if pole_count > 0 {
        let chains = (0..poles.len())
            .filter(|&i| poles[i] && !poles[(i + poles.len() - 1) % poles.len()])
            .count();
        if pole_count < 2 || chains != 1 {
            return Err(unsupported(
                "axis contacts must form one connected boundary chain with at least two vertices",
            ));
        }
    }
    let first = sf
        .vertices
        .iter()
        .enumerate()
        .find(|(i, _)| !poles[*i])
        .ok_or_else(|| invalid("profile lies entirely on axis"))?
        .1;
    let delta = sub(source.vertices[first], origin);
    let h = dot(delta, axis);
    let radial = std::array::from_fn(|k| delta[k] - h * axis[k]);
    let rlength = dot(radial, radial).sqrt();
    if rlength == 0. {
        return Err(unsupported(
            "near-axis radial direction is numerically ambiguous",
        ));
    }
    let radial = radial.map(|v| v / rlength);
    for (i, v) in sf.vertices.iter().enumerate() {
        if poles[i] {
            continue;
        }
        let delta = sub(source.vertices[v], origin);
        let h = dot(delta, axis);
        let r = std::array::from_fn(|k| delta[k] - h * axis[k]);
        if dot(r, radial) <= 0. {
            return Err(unsupported(
                "revolve profile must lie strictly on one radial side; crossing the axis is unsupported",
            ));
        }
        if dot(r, cross(axis, radial)).abs() > extent * 1e-5 {
            return Err(unsupported(
                "profile radial coordinates are not coplanar with the axis",
            ));
        }
    }
    let forward = dot(normal, cross(axis, radial)) > 0.;
    let full = angle == 360.;
    let count = segments as usize;
    let rings = if full { count } else { count + 1 };
    let nonaxis = sf.vertices.len() - pole_count;
    let new_vertices = nonaxis * (rings - 1);
    let surface_edges = (0..sf.vertices.len())
        .filter(|&i| !poles[i] || !poles[(i + 1) % poles.len()])
        .count();
    let new_faces = surface_edges * count + if full { 0 } else { 2 };
    if source
        .vertices
        .len()
        .checked_add(new_vertices)
        .is_none_or(|n| n > 100_000)
        || source.faces.len() - 1 + new_faces > 100_000
    {
        return Err(unsupported(
            "revolve output exceeds 100000 vertex/face budget",
        ));
    }
    // Check the same derived-triangle ceiling used by spatial validation before
    // allocating output geometry. Quads contribute two, pole triangles one.
    let existing_triangles = source
        .faces
        .iter()
        .filter(|(id, _)| **id != face)
        .try_fold(0usize, |sum, (_, f)| {
            Ok::<_, ModelError>(sum + face_triangles(source, f)?.len())
        })?;
    let side_triangles = (0..sf.vertices.len())
        .map(|i| {
            let j = (i + 1) % sf.vertices.len();
            match (poles[i], poles[j]) {
                (true, true) => 0,
                (false, false) => 2,
                _ => 1,
            }
        })
        .sum::<usize>()
        * count;
    let cap_triangles = if full { 0 } else { 2 * (sf.vertices.len() - 2) };
    if existing_triangles + side_triangles + cap_triangles > spatial::MAX_TRIANGLES {
        return Err(unsupported("revolve exceeds derived triangle budget"));
    }
    let allocation_budget = new_vertices as u64
        + new_faces as u64
        + (4 * surface_edges * count + 2 * sf.vertices.len()) as u64;
    source
        .next_id
        .checked_add(allocation_budget)
        .ok_or_else(|| invalid("revolve ID capacity exhausted"))?;
    // Equivalent origins along an axis must not inject a large cancellation
    // offset into the f32 recipe. Use the closest axis point to the profile.
    let original_origin = origin.map(f64::from);
    let along = dot(sub(base, origin), axis);
    let local_origin = std::array::from_fn(|i| original_origin[i] + along * axis[i]);
    let transforms = (1..rings)
        .map(|k| {
            rotation(
                axis,
                f64::from(angle).to_radians() * k as f64 / count as f64,
                local_origin,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Check the actual ordered f32 affine evaluation against Rodrigues in
    // f64 about the requested axis, independently of the rounded matrix and
    // canonical origin. This is a geometry eligibility bound, not a snap.
    for (k, (matrix, offset)) in transforms.iter().enumerate() {
        let theta = f64::from(angle).to_radians() * (k + 1) as f64 / count as f64;
        let (sin, cos) = theta.sin_cos();
        for (i, id) in sf.vertices.iter().enumerate() {
            if poles[i] {
                continue;
            }
            let p = source.vertices[id];
            let delta = sub(p, origin);
            let axial = dot(delta, axis);
            let tangent = cross(axis, delta);
            for row in 0..3 {
                let expected = original_origin[row]
                    + delta[row] * cos
                    + tangent[row] * sin
                    + axis[row] * axial * (1. - cos);
                let xy = matrix[row][0] * p[0] + matrix[row][1] * p[1];
                let actual = (xy + matrix[row][2] * p[2]) + offset[row];
                if !actual.is_finite() || (f64::from(actual) - expected).abs() > extent * 2e-6 {
                    return Err(unsupported(
                        "revolve f32 affine rotation exceeds relative profile-extent error bound 2e-6",
                    ));
                }
            }
        }
    }
    let mut mapped = Vec::with_capacity(rings);
    mapped.push(sf.vertices.clone());
    for (matrix, offset) in transforms {
        let mut ring = Vec::with_capacity(sf.vertices.len());
        for (i, &v) in sf.vertices.iter().enumerate() {
            if poles[i] {
                ring.push(v);
            } else {
                let nv = add_vertex(out, [0.; 3])?;
                let mut r = copy_recipe(v);
                r.vertex = nv;
                r.matrix = matrix;
                r.offset = offset;
                recipes.insert(nv, r);
                ring.push(nv);
            }
        }
        mapped.push(ring);
    }
    out.faces.remove(&face);
    let mut roles = BTreeMap::new();
    let mut faces = Vec::with_capacity(new_faces);
    let mut sides = Vec::with_capacity(surface_edges * count);
    for i in 0..sf.vertices.len() {
        let j = (i + 1) % sf.vertices.len();
        let mut edge_faces = if poles[i] && poles[j] {
            Vec::new()
        } else {
            Vec::with_capacity(count)
        };
        if !(poles[i] && poles[j]) {
            for k in 0..count {
                let next = if k + 1 == rings { 0 } else { k + 1 };
                let u0 = k as f32 / count as f32;
                let u1 = (k + 1) as f32 / count as f32;
                let raw = [mapped[k][i], mapped[k][j], mapped[next][j], mapped[next][i]];
                let uv = [[u0, 0.], [u0, 1.], [u1, 1.], [u1, 0.]];
                let mut vertices = Vec::with_capacity(4);
                let mut uvs = Vec::with_capacity(4);
                for (v, uv) in raw.into_iter().zip(uv) {
                    if vertices.last() != Some(&v) {
                        vertices.push(v);
                        uvs.push(uv);
                    }
                }
                if vertices.first() == vertices.last() {
                    vertices.pop();
                    uvs.pop();
                }
                if vertices.len() < 3 {
                    return Err(invalid("degenerate pole surface recipe"));
                }
                if !forward {
                    vertices.reverse();
                    uvs.reverse();
                }
                let id = add_face(out, vertices, uvs, sf.material)?;
                provenance.insert(id, vec![face]);
                edge_faces.push(id);
                sides.push(id);
                faces.push(id);
            }
        }
        roles.insert(format!("surfaces.edge_{i}"), edge_faces);
    }
    let mut start_cap = vec![];
    let mut end_cap = vec![];
    if !full {
        for (k, reverse, role) in [
            (0, forward, &mut start_cap),
            (rings - 1, !forward, &mut end_cap),
        ] {
            let mut vertices = mapped[k].clone();
            let mut uv = sf.corner_uvs.clone();
            if reverse {
                vertices.reverse();
                uv.reverse();
            }
            let id = add_face(out, vertices, uv, sf.material)?;
            provenance.insert(id, vec![face]);
            role.push(id);
            faces.push(id);
        }
    }
    let meridian_len = sf.vertices.len();
    let mut input_key_to_idx = HashMap::with_capacity(meridian_len);
    for i in 0..meridian_len {
        let j = (i + 1) % meridian_len;
        input_key_to_idx.insert(key([sf.vertices[i], sf.vertices[j]]), i);
    }
    let mut input_edge_slots = vec![None; meridian_len];
    let mut found_edges = 0usize;
    for e in source.edges.values() {
        if let Some(&idx) = input_key_to_idx.get(&key(e.vertices)) {
            input_edge_slots[idx] = Some((e.seam, e.crease));
            found_edges += 1;
            if found_edges == meridian_len {
                break;
            }
        }
    }
    let input_edge_attrs: Vec<(bool, f32)> =
        input_edge_slots.into_iter().map(Option::unwrap).collect();
    let mut attributes = BTreeMap::new();
    for (k, ring) in mapped.iter().enumerate() {
        for (i, &(input_seam, input_crease)) in input_edge_attrs.iter().enumerate() {
            let j = (i + 1) % meridian_len;
            let a = ring[i];
            let b = ring[j];
            if a != b {
                let value = (input_seam || (full && k == 0), input_crease);
                attributes
                    .entry(key([a, b]))
                    .and_modify(|old: &mut (bool, f32)| {
                        old.0 |= value.0;
                        old.1 = old.1.max(value.1);
                    })
                    .or_insert(value);
            }
        }
    }
    // Each profile edge owns a separate chart. Mark every actual UV
    // discontinuity, including orbit boundaries and partial-turn cap borders.
    let mut charts = HashMap::<[VertexId; 2], [[f32; 2]; 2]>::with_capacity(faces.len() * 2);
    for id in &faces {
        let f = &out.faces[id];
        for i in 0..f.vertices.len() {
            let j = (i + 1) % f.vertices.len();
            let pair = [f.vertices[i], f.vertices[j]];
            let uv = if pair[0] < pair[1] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            let edge = key(pair);
            if let Some(previous) = charts.insert(edge, uv)
                && previous != uv
            {
                attributes.entry(edge).or_insert((false, 0.)).0 = true;
            }
        }
    }
    prune(out);
    roles.insert("faces".into(), faces);
    roles.insert("sides".into(), sides);
    roles.insert("start_cap".into(), start_cap);
    roles.insert("end_cap".into(), end_cap);
    Ok(RevolveOutput {
        roles,
        edge_attributes: attributes,
    })
}
