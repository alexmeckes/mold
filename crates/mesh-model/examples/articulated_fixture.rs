//! Independent small hinge/slider hierarchy for external importer verification.
use mesh_model::{articulated::*, assembly::*, *};
use std::{collections::BTreeMap, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: articulated_fixture OUTPUT_DIRECTORY")?,
    );
    std::fs::create_dir_all(&path)?;
    let m = evaluate_reference(&plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size: [1.; 3] }),
    )?)?;
    let base = assembly::resolve(
        &m,
        &assembly::Spec {
            parts: vec![Part {
                name: "piece".into(),
                faces: m.faces.keys().copied().collect(),
                pivot: [0.; 3],
                sockets: BTreeMap::new(),
            }],
            instances: [("root", 0.), ("child", 2.), ("tip", 3.)]
                .into_iter()
                .map(|(name, x)| Instance {
                    name: name.into(),
                    part: "piece".into(),
                    placement: Placement::Frame {
                        frame: Frame {
                            translation: [x, 0., 0.],
                            ..Frame::default()
                        },
                    },
                })
                .collect(),
        },
    )?;
    let rig = Rig {
        links: vec![
            Link {
                instance: "root".into(),
                parent: None,
                joint: Some(Joint {
                    name: "hinge".into(),
                    kind: JointKind::Hinge {
                        axis: [0., 0., 1.],
                        pivot: [0.5, 0., 0.],
                    },
                    min: 0.,
                    max: 2.,
                    default: 0.,
                }),
            },
            Link {
                instance: "child".into(),
                parent: Some("root".into()),
                joint: Some(Joint {
                    name: "slider".into(),
                    kind: JointKind::Slider { axis: [1., 0., 0.] },
                    min: 0.,
                    max: 2.,
                    default: 0.,
                }),
            },
            Link {
                instance: "tip".into(),
                parent: Some("child".into()),
                joint: None,
            },
        ],
        clips: vec![Clip {
            name: "open".into(),
            tracks: vec![
                Track {
                    joint: "hinge".into(),
                    keys: vec![
                        Keyframe {
                            time: 0.,
                            value: 0.,
                        },
                        Keyframe {
                            time: 2.,
                            value: std::f32::consts::FRAC_PI_2,
                        },
                    ],
                    interpolation: Interpolation::Linear,
                },
                Track {
                    joint: "slider".into(),
                    keys: vec![
                        Keyframe {
                            time: 0.,
                            value: 0.,
                        },
                        Keyframe {
                            time: 2.,
                            value: 1.,
                        },
                    ],
                    interpolation: Interpolation::Linear,
                },
            ],
        }],
        colliders: vec![Attachment {
            name: "tip_collision".into(),
            instance: "tip".into(),
            shape: collision::Shape::Box { size: [1.; 3] },
            frame: Frame::default(),
        }],
    };
    std::fs::write(
        path.join("independent.glb"),
        game::assembly_export::glb_articulated(
            &base,
            &rig,
            &BTreeMap::new(),
            &game::export::Options::default(),
        )?,
    )?;
    let mut samples = vec![];
    for time in [0., 0.5, 1., 1.5, 2.] {
        let posed = sample_clip(&base, &rig, "open", time)?;
        let instances = posed
            .assembly
            .instances
            .iter()
            .map(|i| (i.name.clone(), serde_json::to_value(&i.frame).unwrap()))
            .collect::<BTreeMap<_, _>>();
        let bounds = &posed.collision.as_ref().unwrap().parts[0].bounds;
        let x = (bounds.min[0] + bounds.max[0]) * 0.5;
        let y = (bounds.min[1] + bounds.max[1]) * 0.5;
        let collision = posed.collision.as_ref().unwrap();
        let origin = [f64::from(x) + 3., f64::from(y) + 2., 10.];
        let direction = [-3., -2., -10.];
        let oblique_hit = collision::ray_cast(collision, origin, direction)?.map(|h| h.part);
        let axis_origin = [f64::from(x), f64::from(y), 10.];
        let axis_hit = collision::ray_cast(collision, axis_origin, [0., 0., -1.])?.map(|h| h.part);
        let miss = collision::ray_cast(collision, [50., 50., 10.], [0., 0., -1.])?.map(|h| h.part);
        samples.push(serde_json::json!({"clip":"open","time":time,"instances":instances,"points":[{"instance":"root","local":[0.5,0.,0.],"world":[0.5,0.,0.]}],"collider_bounds":{"tip_collision":bounds},"rays":[{"origin":origin,"direction":direction,"hit":oblique_hit},{"origin":[50.,50.,10.],"direction":[0.,0.,-1.],"hit":miss}],"axis_aligned_rays":[{"origin":axis_origin,"direction":[0.,0.,-1.],"hit":axis_hit}]}));
    }
    let local = collision::build(&collision::Spec {
        parts: vec![collision::Part {
            name: "tip_collision".into(),
            shape: collision::Shape::Box { size: [1.; 3] },
            frame: Frame::default(),
        }],
    })?;
    let points = local.parts[0]
        .mesh
        .vertices
        .values()
        .copied()
        .collect::<Vec<_>>();
    std::fs::write(
        path.join("independent-expectations.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"samples":samples,"colliders":[{"name":"tip_collision","instance":"tip","frame":Frame::default(),"points":points}]}),
        )?,
    )?;
    std::fs::write(
        path.join("independent-rig.json"),
        serde_json::to_vec_pretty(&rig)?,
    )?;
    Ok(())
}
