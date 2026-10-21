//! Closed thickness for an isolated planar profile. Logical boundary planning is
//! CPU work; translated positions and every cap/wall corner are GPU recipes.
use super::*;

pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    height: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !height.is_finite() || height <= 0. {
        return Err(invalid("profile height must be finite and positive"));
    }
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing profile face"))?;
    let selected = sf.vertices.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(&id, f)| id != face && f.vertices.iter().any(|v| selected.contains(v)))
    {
        return Err(unsupported("profile extrusion requires an isolated face"));
    }
    let ranges = sf.ring_ranges()?;
    let outer = &sf.vertices[ranges[0].clone()];
    let origin = source.vertices[&outer[0]];
    let mut normal = [0.; 3];
    for pair in outer[1..].windows(2) {
        let c = cross(
            sub(source.vertices[&pair[0]], origin),
            sub(source.vertices[&pair[1]], origin),
        );
        for k in 0..3 {
            normal[k] += c[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length == 0. {
        return Err(invalid("profile normal is undefined"));
    }
    let offset = normal.map(|x| ((x / length) * f64::from(height)) as f32);
    if offset.iter().any(|x| !x.is_finite()) || offset.iter().all(|&x| x == 0.) {
        return Err(invalid("profile height is not representable"));
    }
    let mut mapped = BTreeMap::new();
    for &v in &sf.vertices {
        let nv = add_vertex(out, [0.; 3])?;
        let mut recipe = copy_recipe(v);
        recipe.vertex = nv;
        recipe.offset = offset;
        recipes.insert(nv, recipe);
        mapped.insert(v, nv);
    }
    // Keep the persistent source face as the bottom and reverse each ring,
    // including its per-corner UVs, rather than reversing flattened boundaries.
    let bottom = out.faces.get_mut(&face).unwrap();
    for range in &ranges {
        bottom.vertices[range.clone()].reverse();
        bottom.corner_uvs[range.clone()].reverse();
    }
    let top = FaceId(alloc(out)?);
    let mut cap = sf.clone();
    cap.vertices = sf.vertices.iter().map(|v| mapped[v]).collect();
    out.faces.insert(top, cap);
    provenance.insert(face, vec![face]);
    provenance.insert(top, vec![face]);
    let mut outer_walls = vec![];
    let mut hole_walls = vec![];
    let mut roles = BTreeMap::new();
    for (ring, range) in ranges.iter().enumerate() {
        let mut walls = vec![];
        for k in range.clone() {
            let j = if k + 1 == range.end {
                range.start
            } else {
                k + 1
            };
            let (a, b) = (sf.vertices[k], sf.vertices[j]);
            let id = add_face(
                out,
                vec![a, b, mapped[&b], mapped[&a]],
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                sf.material,
            )?;
            provenance.insert(id, vec![face]);
            walls.push(id);
        }
        if ring == 0 {
            outer_walls = walls;
        } else {
            hole_walls.extend(walls.iter().copied());
            roles.insert(format!("hole_walls.{}", sf.hole_names[ring - 1]), walls);
        }
    }
    roles.insert("top".into(), vec![top]);
    roles.insert("cap".into(), vec![top]);
    roles.insert("bottom".into(), vec![face]);
    roles.insert("outer_walls".into(), outer_walls);
    roles.insert("hole_walls".into(), hole_walls.clone());
    roles.insert("allholewalls".into(), hole_walls);
    Ok(roles)
}
