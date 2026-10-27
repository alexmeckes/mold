//! Explicitly sampled XY terrain with immutable authored cell diagonals.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HeightfieldDiagonal {
    SouthwestNortheast,
    SoutheastNorthwest,
}

type Roles = (
    BTreeMap<String, Vec<FaceId>>,
    BTreeMap<String, Vec<VertexId>>,
);

pub(super) fn append(
    m: &mut PolyMesh,
    size: [f32; 2],
    divisions: [u32; 2],
    heights: &[f32],
    diagonal: HeightfieldDiagonal,
    base: Option<f32>,
    material: u32,
) -> Result<Roles, ModelError> {
    if size.iter().any(|v| !v.is_finite() || *v <= 0.)
        || divisions.iter().any(|n| !(1..=32).contains(n))
    {
        return Err(invalid(
            "heightfield requires positive finite XY size and divisions 1..32",
        ));
    }
    let [nx, ny] = divisions.map(|v| v as usize);
    if heights.len() != (nx + 1) * (ny + 1) || heights.iter().any(|h| !h.is_finite()) {
        return Err(invalid(
            "heightfield requires one finite height per row-major XY grid vertex",
        ));
    }
    if base.is_some_and(|b| !b.is_finite() || heights.iter().any(|h| b >= *h)) {
        return Err(invalid(
            "heightfield base must be finite and strictly below every height",
        ));
    }
    let mut top = Vec::with_capacity(heights.len());
    let mut bottom = Vec::new();
    let mut borders: BTreeMap<String, Vec<VertexId>> = BTreeMap::new();
    for y in 0..=ny {
        for x in 0..=nx {
            let p = [
                ((x as f64 / nx as f64 - 0.5) * f64::from(size[0])) as f32,
                ((y as f64 / ny as f64 - 0.5) * f64::from(size[1])) as f32,
                heights[y * (nx + 1) + x],
            ];
            let id = add_vertex(m, p)?;
            top.push(id);
            for (name, on) in [
                ("south", y == 0),
                ("north", y == ny),
                ("west", x == 0),
                ("east", x == nx),
            ] {
                if on {
                    borders.entry(name.into()).or_default().push(id);
                }
            }
            if let Some(b) = base {
                bottom.push(add_vertex(m, [p[0], p[1], b])?);
            }
        }
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> = BTreeMap::from([
        ("top".into(), vec![]),
        ("side".into(), vec![]),
        ("bottom".into(), vec![]),
    ]);
    let uv = |i: usize| {
        [
            (i % (nx + 1)) as f32 / nx as f32,
            (i / (nx + 1)) as f32 / ny as f32,
        ]
    };
    for y in 0..ny {
        for x in 0..nx {
            let a = y * (nx + 1) + x;
            let [a, b, c, d] = [a, a + 1, a + nx + 2, a + nx + 1];
            let tris = match diagonal {
                HeightfieldDiagonal::SouthwestNortheast => [[a, b, c], [a, c, d]],
                HeightfieldDiagonal::SoutheastNorthwest => [[a, b, d], [b, c, d]],
            };
            for t in tris {
                roles.get_mut("top").unwrap().push(add_face(
                    m,
                    t.map(|i| top[i]).to_vec(),
                    t.map(uv).to_vec(),
                    material,
                )?);
                if base.is_some() {
                    let t = [t[2], t[1], t[0]];
                    roles.get_mut("bottom").unwrap().push(add_face(
                        m,
                        t.map(|i| bottom[i]).to_vec(),
                        t.map(uv).to_vec(),
                        material,
                    )?);
                }
            }
        }
    }
    let mut perimeter = Vec::new();
    perimeter.extend(0..=nx);
    perimeter.extend((1..=ny).map(|y| y * (nx + 1) + nx));
    perimeter.extend((0..nx).rev().map(|x| ny * (nx + 1) + x));
    perimeter.extend((1..ny).rev().map(|y| y * (nx + 1)));
    if base.is_some() {
        for i in 0..perimeter.len() {
            let a = perimeter[i];
            let b = perimeter[(i + 1) % perimeter.len()];
            roles.get_mut("side").unwrap().push(add_face(
                m,
                vec![top[b], top[a], bottom[a], bottom[b]],
                vec![[1., 1.], [0., 1.], [0., 0.], [1., 0.]],
                material,
            )?);
        }
    }
    borders.insert(
        "border".into(),
        perimeter.into_iter().map(|i| top[i]).collect(),
    );
    borders.insert("top".into(), top);
    borders.insert("bottom".into(), bottom);
    Ok((roles, borders))
}
