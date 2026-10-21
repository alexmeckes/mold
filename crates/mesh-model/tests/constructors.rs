use mesh_model::*;
use std::collections::BTreeSet;
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}
#[test]
fn sampled_constructors_match_independent_faceted_volume_and_genus() {
    let n = 8;
    let factor = n as f64 * (std::f64::consts::TAU / n as f64).sin();
    for (primitive, expected, chi) in [
        (
            Primitive::Sphere {
                radius: 1.,
                segments: n,
                rings: 2,
            },
            factor / 3.,
            2,
        ),
        (
            Primitive::Cone {
                radius: 1.,
                height: 2.,
                segments: n,
            },
            factor / 3.,
            2,
        ),
        (
            Primitive::Frustum {
                bottom_radius: 2.,
                top_radius: 1.,
                height: 2.,
                segments: n,
            },
            factor * 7. / 3.,
            2,
        ),
        (
            Primitive::Torus {
                major_radius: 3.,
                minor_radius: 1.,
                segments: n,
                minor_segments: 4,
            },
            factor * 6.,
            0,
        ),
        (
            Primitive::Capsule {
                radius: 1.,
                cylinder_height: 2.,
                segments: n,
                hemisphere_rings: 1,
            },
            factor * (1. + 1. / 3.),
            2,
        ),
        (
            Primitive::Capsule {
                radius: 1.,
                cylinder_height: 0.,
                segments: n,
                hemisphere_rings: 1,
            },
            factor / 3.,
            2,
        ),
    ] {
        let p = plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap();
        let m = evaluate_reference(&p).unwrap();
        validate(&m).unwrap();
        assert!((volume(&m) - expected).abs() < expected * 2e-6);
        let t = triangulate(&m).unwrap();
        let mut edges = BTreeSet::new();
        for f in &t.mesh.triangles {
            for i in 0..3 {
                let mut e = [f[i], f[(i + 1) % 3]];
                e.sort();
                edges.insert(e);
            }
        }
        assert_eq!(
            t.mesh.positions.len() as isize - edges.len() as isize
                + t.mesh.triangles.len() as isize,
            chi
        );
        assert!(m.edges.values().any(|e| e.seam));
    }
}
#[test]
fn constructor_invalid_parameters_reject_without_touching_source() {
    let base = PolyMesh::default();
    for primitive in [
        Primitive::Sphere {
            radius: f32::NAN,
            segments: 8,
            rings: 4,
        },
        Primitive::Sphere {
            radius: 1.,
            segments: 8,
            rings: 64,
        },
        Primitive::Cone {
            radius: 0.,
            height: 2.,
            segments: 8,
        },
        Primitive::Frustum {
            bottom_radius: 1.,
            top_radius: 0.,
            height: 2.,
            segments: 8,
        },
        Primitive::Torus {
            major_radius: 1.,
            minor_radius: 1.,
            segments: 8,
            minor_segments: 8,
        },
        Primitive::Capsule {
            radius: 1.,
            cylinder_height: -1.,
            segments: 8,
            hemisphere_rings: 4,
        },
        Primitive::Capsule {
            radius: 1.,
            cylinder_height: 1.,
            segments: 8,
            hemisphere_rings: 32,
        },
    ] {
        assert!(plan(&base, &Operation::Primitive(primitive)).is_err());
        assert_eq!(base, PolyMesh::default());
    }
}
