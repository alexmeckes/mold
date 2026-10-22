//! Semantic secondary targets for mesh editing.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MergeTarget {
    Vertex { selection: String },
    Position { position: [f32; 3] },
}

pub(crate) fn side_faces(c: &crate::Content, name: &str) -> crate::Result<Vec<mesh_model::FaceId>> {
    crate::resolve(c, name)?
        .entities
        .into_iter()
        .map(|e| match e {
            crate::EntityRef::Face(id) => Ok(id),
            _ => Err(crate::DocumentError::Invalid(
                "side_faces requires only faces".into(),
            )),
        })
        .collect()
}

pub(crate) fn slide_rails(
    mesh: &mesh_model::PolyMesh,
    moving: &std::collections::BTreeSet<mesh_model::VertexId>,
    direction: &[f32; 3],
    min_dot: f32,
) -> crate::Result<Vec<[mesh_model::VertexId; 2]>> {
    let length = direction
        .iter()
        .map(|&v| f64::from(v).powi(2))
        .sum::<f64>()
        .sqrt();
    if !length.is_finite()
        || length <= 0.
        || !min_dot.is_finite()
        || !(0.0..=1.0).contains(&min_dot)
    {
        return Err(crate::DocumentError::Invalid(
            "slide direction must be finite nonzero and min_dot in [0,1]".into(),
        ));
    }
    if moving.is_empty() || moving.len() > 256 {
        return Err(crate::DocumentError::Invalid(
            "vertex slide requires 1..256 moving vertices".into(),
        ));
    }
    let mut rails = Vec::new();
    for &v in moving {
        let origin = mesh
            .vertices
            .get(&v)
            .ok_or_else(|| crate::DocumentError::Invalid("missing slide vertex".into()))?;
        let targets = mesh
            .edges
            .values()
            .filter_map(|e| {
                let target = if e.vertices[0] == v {
                    e.vertices[1]
                } else if e.vertices[1] == v {
                    e.vertices[0]
                } else {
                    return None;
                };
                if moving.contains(&target) {
                    return None;
                }
                let delta: [f64; 3] = std::array::from_fn(|k| {
                    f64::from(mesh.vertices[&target][k]) - f64::from(origin[k])
                });
                let distance = delta.iter().map(|d| d * d).sum::<f64>().sqrt();
                let alignment = (0..3)
                    .map(|k| delta[k] * f64::from(direction[k]))
                    .sum::<f64>()
                    / (distance * length);
                (alignment >= f64::from(min_dot)).then_some(target)
            })
            .collect::<Vec<_>>();
        if targets.len() != 1 {
            return Err(crate::DocumentError::Invalid(format!(
                "slide rail direction must resolve exactly one neighbor at vertex {}; found {}",
                v.0,
                targets.len()
            )));
        }
        rails.push([v, targets[0]]);
    }
    Ok(rails)
}

pub(crate) fn pin_vertices(
    c: &crate::Content,
    name: &str,
) -> crate::Result<Vec<mesh_model::VertexId>> {
    crate::resolve(c, name)?
        .entities
        .into_iter()
        .map(|e| match e {
            crate::EntityRef::Vertex(id) => Ok(id),
            _ => Err(crate::DocumentError::Invalid(
                "pins requires only vertices".into(),
            )),
        })
        .collect()
}

pub(crate) fn single_vertex(c: &crate::Content, name: &str) -> crate::Result<mesh_model::VertexId> {
    let selected = pin_vertices(c, name)?;
    match selected.as_slice() {
        [vertex] => Ok(*vertex),
        _ => Err(crate::DocumentError::Invalid(
            "seed requires exactly one vertex".into(),
        )),
    }
}
pub(crate) fn selected_edges(
    c: &crate::Content,
    name: &str,
) -> crate::Result<Vec<mesh_model::EdgeId>> {
    crate::resolve(c, name)?
        .entities
        .into_iter()
        .map(|e| match e {
            crate::EntityRef::Edge(id) => Ok(id),
            _ => Err(crate::DocumentError::Invalid(
                "secondary loop requires only edges".into(),
            )),
        })
        .collect()
}

pub(crate) fn single_face(c: &crate::Content, name: &str) -> crate::Result<mesh_model::FaceId> {
    let faces = side_faces(c, name)?;
    match faces.as_slice() {
        [face] => Ok(*face),
        _ => Err(crate::DocumentError::Invalid(
            "reference_face requires exactly one face".into(),
        )),
    }
}
