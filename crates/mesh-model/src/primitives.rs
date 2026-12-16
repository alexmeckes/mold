//! Primitive mesh constructors.
use crate::{
    ModelError, PolyMesh, Profile, add_face, add_vertex, constructors, invalid, profile,
    unsupported,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Primitive {
    Sphere {
        radius: f32,
        segments: u32,
        rings: u32,
    },
    Cone {
        radius: f32,
        height: f32,
        segments: u32,
    },
    Frustum {
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        segments: u32,
    },
    Torus {
        major_radius: f32,
        minor_radius: f32,
        segments: u32,
        minor_segments: u32,
    },
    Capsule {
        radius: f32,
        cylinder_height: f32,
        segments: u32,
        hemisphere_rings: u32,
    },
    Profile {
        profile: Profile,
    },
    Plane {
        size: [f32; 2],
    },
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
        segments: u32,
    },
}

pub(crate) fn primitive_mesh(m: &mut PolyMesh, p: &Primitive) -> Result<(), ModelError> {
    if !m.vertices.is_empty() || !m.faces.is_empty() {
        return Err(unsupported("primitive creation requires an empty mesh"));
    }
    let uv4 = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    match *p {
        Primitive::Sphere { .. }
        | Primitive::Cone { .. }
        | Primitive::Frustum { .. }
        | Primitive::Torus { .. }
        | Primitive::Capsule { .. } => constructors::build(m, p)?,
        Primitive::Profile { ref profile } => profile::append(m, profile)?,
        Primitive::Plane { size } => {
            if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
                return Err(invalid("positive finite primitive dimensions required"));
            }
            let mut vs = vec![];
            for p in [
                [-size[0] / 2., -size[1] / 2., 0.],
                [size[0] / 2., -size[1] / 2., 0.],
                [size[0] / 2., size[1] / 2., 0.],
                [-size[0] / 2., size[1] / 2., 0.],
            ] {
                vs.push(add_vertex(m, p)?);
            }
            add_face(m, vs, uv4, 0)?;
        }
        Primitive::Box { size } => {
            if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
                return Err(invalid("positive finite primitive dimensions required"));
            }
            let mut vs = vec![];
            for z in [-1., 1.] {
                for [x, y] in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                    vs.push(add_vertex(
                        m,
                        [x * size[0] / 2., y * size[1] / 2., z * size[2] / 2.],
                    )?);
                }
            }
            for ring in [
                [0, 3, 2, 1],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [1, 2, 6, 5],
                [2, 3, 7, 6],
                [3, 0, 4, 7],
            ] {
                add_face(m, ring.map(|i| vs[i]).to_vec(), uv4.clone(), 0)?;
            }
        }
        Primitive::Cylinder {
            radius,
            height,
            segments,
        } => {
            if !radius.is_finite()
                || radius <= 0.
                || !height.is_finite()
                || height <= 0.
                || !(3..=64).contains(&segments)
            {
                return Err(unsupported(
                    "cylinder requires positive finite dimensions and 3..64 segments",
                ));
            }
            let n = segments as usize;
            let mut vs = vec![];
            for z in [-height / 2., height / 2.] {
                for i in 0..n {
                    let a = i as f32 * std::f32::consts::TAU / n as f32;
                    vs.push(add_vertex(m, [radius * a.cos(), radius * a.sin(), z])?);
                }
            }
            let capuv = |i: usize| {
                let p = m.vertices[&vs[i]];
                [p[0] / (2. * radius) + 0.5, p[1] / (2. * radius) + 0.5]
            };
            let bottom = (0..n).rev().collect::<Vec<_>>();
            let top = (n..2 * n).collect::<Vec<_>>();
            let buv = bottom.iter().map(|&i| capuv(i)).collect();
            let tuv = top.iter().map(|&i| capuv(i)).collect();
            add_face(m, bottom.iter().map(|&i| vs[i]).collect(), buv, 0)?;
            add_face(m, top.iter().map(|&i| vs[i]).collect(), tuv, 0)?;
            for i in 0..n {
                let j = (i + 1) % n;
                add_face(m, vec![vs[i], vs[j], vs[j + n], vs[i + n]], uv4.clone(), 0)?;
            }
        }
    }
    Ok(())
}
