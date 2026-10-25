//! Authored path coordinates and section stations retain f64 through regeneration.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::{
    authored_surface_profiles::{Node, Section},
    quad_profile_network::WallKnot,
};

pub type SelectionParams = mesh_model::authored_surface_profiles::Params<f64>;
pub type ProgramParams = mesh_model::authored_surface_profiles::Params<Scalar>;

pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    if !(2..=32).contains(&params.nodes.len())
        || !(1..=2).contains(&params.paths.len())
        || !(2..=8).contains(&params.turn_segments)
        || !(1..=8).contains(&params.section.wall_profile.len())
    {
        return Err(failure(
            None,
            "surface profile paths exceed authored control budgets",
        ));
    }
    let value = |v: &Scalar| v.evaluate_f64(p);
    let optional = |v: &Option<Scalar>| v.as_ref().map(&value).transpose();
    Ok(SelectionParams {
        nodes: params
            .nodes
            .iter()
            .map(|n| {
                Ok(Node {
                    position: [
                        value(&n.position[0])?,
                        value(&n.position[1])?,
                        value(&n.position[2])?,
                    ],
                    radius: value(&n.radius)?,
                    width: optional(&n.width)?,
                    floor_width: optional(&n.floor_width)?,
                    depth: optional(&n.depth)?,
                })
            })
            .collect::<Result<_>>()?,
        paths: params.paths.clone(),
        section: Section {
            width: value(&params.section.width)?,
            floor_width: value(&params.section.floor_width)?,
            depth: value(&params.section.depth)?,
            wall_profile: params
                .section
                .wall_profile
                .iter()
                .map(|k| {
                    Ok(WallKnot {
                        offset: value(&k.offset)?,
                        depth: value(&k.depth)?,
                    })
                })
                .collect::<Result<_>>()?,
            floor_collar: value(&params.section.floor_collar)?,
            shoulder_collar: value(&params.section.shoulder_collar)?,
            max_displacement: value(&params.section.max_displacement)?,
        },
        turn_segments: params.turn_segments,
        direction: [
            value(&params.direction[0])?,
            value(&params.direction[1])?,
            value(&params.direction[2])?,
        ],
        max_normal_angle_degrees: value(&params.max_normal_angle_degrees)?,
        max_source_deviation: value(&params.max_source_deviation)?,
    })
}

pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::SurfaceProfilePaths { .. })
        && (target.entity_kind != EntityKind::Face
            || target.min_count < 1
            || target.max_count > 256)
    {
        return Err(failure(
            None,
            "surface profile paths require count-checked 1..256 source faces",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub(crate) fn direct_params() -> Value {
        json!({
            "nodes":[{"position":[-1.25,0.375,0.],"radius":0.},{"position":[1.25,0.375,0.],"radius":0.}],
            "paths":[{"nodes":[0,1],"closed":false}],
            "section":{"width":0.25,"floor_width":0.125,"depth":-0.125,"wall_profile":[{"offset":0.0625,"depth":-0.0625}],"floor_collar":0.03125,"shoulder_collar":0.0625,"max_displacement":0.25},
            "turn_segments":2,"direction":[0.,0.,1.],"max_normal_angle_degrees":45.,"max_source_deviation":0.125
        })
    }

    pub(crate) fn variant_program() -> Program {
        serde_json::from_value(json!({
            "version":1,"parameters":{"width":{"value":0.25,"min":0.125,"max":0.5},"point":{"value":1.25,"min":1.,"max":1.5}},
            "steps":[
                {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[8,8],"divisions":[4,4]},"origin":[0,0,0],"material":3}},
                {"name":"profile","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":"surface_profile_paths","params":direct_params()}}}
            ]
        })).unwrap()
    }

    #[test]
    fn authored_path_scalar_compilation_preserves_f64_and_checks_targets() {
        let p = variant_program();
        let precise = 0.100000000000123_f64;
        let mut v = direct_params();
        v["nodes"][0]["position"][0] = json!(precise);
        v["nodes"][0]["radius"] = json!(precise);
        for field in ["width", "floor_width", "depth"] {
            v["nodes"][0][field] = json!(precise);
        }
        for field in [
            "width",
            "floor_width",
            "depth",
            "floor_collar",
            "shoulder_collar",
            "max_displacement",
        ] {
            v["section"][field] = json!(precise);
        }
        v["section"]["wall_profile"][0]["offset"] = json!(precise);
        v["section"]["wall_profile"][0]["depth"] = json!(precise);
        v["direction"][0] = json!(precise);
        v["max_normal_angle_degrees"] = json!(precise);
        v["max_source_deviation"] = json!(precise);
        let params: ProgramParams = serde_json::from_value(v.clone()).unwrap();
        let expected: SelectionParams = serde_json::from_value(v).unwrap();
        assert_eq!(compile(&params, &p).unwrap(), expected);
        let crate::program::Action::Edit {
            mut target,
            operation,
        } = p.steps[1].action.clone()
        else {
            unreachable!()
        };
        assert!(validate_targets(&operation, &target).is_ok());
        target.entity_kind = EntityKind::Edge;
        assert!(validate_targets(&operation, &target).is_err());
        target.entity_kind = EntityKind::Face;
        target.max_count = 257;
        assert!(validate_targets(&operation, &target).is_err());
    }
    struct Reference;
    impl crate::Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }

    #[test]
    fn authored_path_program_preview_replay_native_regeneration_and_atomic_rejection() {
        let mut p = variant_program();
        let crate::program::Action::Edit {
            operation: Edit::SurfaceProfilePaths { params },
            ..
        } = &mut p.steps[1].action
        else {
            unreachable!()
        };
        params.section.width =
            Scalar::Parameter(serde_json::from_value(json!({"parameter":"width"})).unwrap());
        params.nodes[1].position[0] =
            Scalar::Parameter(serde_json::from_value(json!({"parameter":"point"})).unwrap());
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        let before = doc.content().clone();
        let command = crate::Command::DefineProgram { program: p };
        let private = doc
            .prepare_commands("paths", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), &before);
        doc.commit(private).unwrap();
        assert!(
            doc.apply_commands("paths", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        for role in ["faces", "floor", "walls", "shoulders"] {
            assert!(
                !doc.resolve_selection(&format!("$profile.{role}"))
                    .unwrap()
                    .is_empty()
            );
        }
        let baseline = doc.content().clone();
        let mut reopened = crate::Document::from_json(&doc.to_json().unwrap()).unwrap();
        for d in [&mut doc, &mut reopened] {
            d.apply_commands(
                "dimensions",
                vec![crate::Command::SetParameters {
                    values: [("width".into(), 0.3125), ("point".into(), 1.375)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(doc.content(), reopened.content());
        assert_ne!(doc.content().mesh, baseline.mesh);
        let maximum = |c: &crate::Content, role: &str, axis: usize| {
            c.outputs[role]
                .entities
                .iter()
                .map(|r| {
                    let crate::EntityRef::Vertex(id) = r else {
                        panic!("vertex role")
                    };
                    c.mesh.vertices[id][axis]
                })
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert_eq!(maximum(&baseline, "profile.vertices.centerline", 0), 1.25);
        assert_eq!(
            maximum(doc.content(), "profile.vertices.centerline", 0),
            1.375
        );
        assert_eq!(maximum(&baseline, "profile.vertices.profile_2", 1), 0.625);
        assert_eq!(
            maximum(doc.content(), "profile.vertices.profile_2", 1),
            0.6875
        );
        let before_ids = &baseline.outputs["profile.faces"].entities;
        let after_ids = &doc.content().outputs["profile.faces"].entities;
        assert!(before_ids.iter().all(|id| !after_ids.contains(id)));
        let before = doc.content().clone();
        let revision = doc.revision();
        assert!(
            doc.apply_commands(
                "invalid",
                vec![crate::Command::SetParameters {
                    values: [("width".into(), 0.125)].into()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
        doc.undo().unwrap();
        assert_eq!(doc.content(), &baseline);
        doc.redo().unwrap();
        assert_eq!(doc.content(), &before);
    }

    #[test]
    fn authored_path_selection_wrapper_resolves_faces_and_rejects_wrong_kind_atomically() {
        let mut p = variant_program();
        let last = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::SurfaceProfilePaths { params },
        } = last.action
        else {
            unreachable!()
        };
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        doc.apply_commands(
            "source",
            vec![
                crate::Command::DefineProgram { program: p.clone() },
                crate::Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let selection = target.resolve(doc.content(), "profile").unwrap();
        doc.apply_commands(
            "faces",
            vec![crate::Command::SetSelection {
                name: "patch".into(),
                selection,
            }],
            &mut Reference,
        )
        .unwrap();
        let vertex = doc.mesh().vertices.keys().next().unwrap().0;
        doc.set_selection("point", EntityKind::Vertex, vec![vertex])
            .unwrap();
        let params = Box::new(compile(&params, &p).unwrap());
        let before = doc.content().clone();
        let op = crate::SelectionOperation::SurfaceProfilePaths { params };
        let bad = crate::Command::ApplyToSelection {
            name: "point".into(),
            operation: op.clone(),
            output_prefix: Some("paths".into()),
        };
        assert!(
            doc.apply_commands("wrong-kind", vec![bad], &mut Reference)
                .is_err()
        );
        assert_eq!(doc.content(), &before);
        doc.apply_commands(
            "paths",
            vec![crate::Command::ApplyToSelection {
                name: "patch".into(),
                operation: op,
                output_prefix: Some("paths".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(!doc.resolve_selection("$paths.walls").unwrap().is_empty());
    }

    #[test]
    fn authored_path_malformed_graphs_reject_without_publishing() {
        let mut source_program = variant_program();
        source_program.steps.pop();
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        doc.apply_commands(
            "source",
            vec![
                crate::Command::DefineProgram {
                    program: source_program,
                },
                crate::Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let faces = doc.mesh().faces.keys().copied().collect::<Vec<_>>();
        for case in [
            "missing_index",
            "unused_node",
            "repeated_node",
            "ambiguous_join",
        ] {
            let mut params = direct_params();
            match case {
                "missing_index" => params["paths"][0]["nodes"][1] = json!(99),
                "unused_node" => {
                    params["nodes"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"position":[0.,1.,0.],"radius":0.}));
                }
                "repeated_node" => params["paths"][0]["nodes"] = json!([0, 1, 0]),
                _ => params["paths"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"nodes":[0,1],"closed":false})),
            }
            let before = doc.to_json().unwrap();
            let before: Value = serde_json::from_str(&before).unwrap();
            assert!(
                doc.apply_commands(
                    case,
                    vec![crate::Command::Operation {
                        operation: mesh_model::Operation::SurfaceProfilePaths {
                            faces: faces.clone(),
                            params: Box::new(serde_json::from_value(params).unwrap())
                        },
                        output_prefix: Some("bad".into())
                    }],
                    &mut Reference
                )
                .is_err(),
                "{case}"
            );
            let after: Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
            let mut expected = before["payload"].clone();
            let mut actual = after["payload"].clone();
            expected.as_object_mut().unwrap().remove("next_id");
            actual.as_object_mut().unwrap().remove("next_id");
            assert_eq!(actual, expected, "{case}");
        }
    }
}
