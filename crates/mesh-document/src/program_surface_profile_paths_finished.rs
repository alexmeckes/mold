//! Finishing controls preserve authored f64 values through parameter regeneration.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::authored_surface_profiles::{
    Ending, InteriorFill, InteriorGuide, JunctionBlend, Outlet,
};

pub type SelectionParams = mesh_model::authored_surface_profiles::FinishedParams<f64>;
pub type ProgramParams = mesh_model::authored_surface_profiles::FinishedParams<Scalar>;

pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    if params
        .interior
        .as_ref()
        .is_some_and(|v| !(1..=8).contains(&v.rows) || v.guides.len() > 64)
        || params
            .junction
            .as_ref()
            .is_some_and(|v| !(2..=8).contains(&v.segments))
        || params.endings.len() > 2
        || params.outlets.len() > 1
        || params
            .endings
            .iter()
            .any(|v| !(2..=8).contains(&v.segments))
    {
        return Err(failure(
            None,
            "authored path finishing exceeds control budgets",
        ));
    }
    let value = |v: &Scalar| v.evaluate_f64(p);
    let point =
        |v: &[Scalar; 3]| -> Result<[f64; 3]> { Ok([value(&v[0])?, value(&v[1])?, value(&v[2])?]) };
    Ok(SelectionParams {
        base: crate::program_surface_profile_paths::compile(&params.base, p)?,
        interior: params
            .interior
            .as_ref()
            .map(|v| -> Result<_> {
                Ok(InteriorFill {
                    rows: v.rows,
                    pole: point(&v.pole)?,
                    guides: v
                        .guides
                        .iter()
                        .map(|g| -> Result<_> {
                            Ok(InteriorGuide {
                                boundary_station: g.boundary_station,
                                control: point(&g.control)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                })
            })
            .transpose()?,
        junction: params
            .junction
            .as_ref()
            .map(|v| -> Result<_> {
                Ok(JunctionBlend {
                    radius: value(&v.radius)?,
                    support_spacing: value(&v.support_spacing)?,
                    pole_offset: [value(&v.pole_offset[0])?, value(&v.pole_offset[1])?],
                    segments: v.segments,
                })
            })
            .transpose()?,
        endings: params
            .endings
            .iter()
            .map(|v| -> Result<_> {
                Ok(Ending {
                    node: v.node,
                    style: v.style.clone(),
                    length: value(&v.length)?,
                    tip_width: value(&v.tip_width)?,
                    depth_fraction: value(&v.depth_fraction)?,
                    segments: v.segments,
                })
            })
            .collect::<Result<_>>()?,
        outlets: params
            .outlets
            .iter()
            .map(|v| -> Result<_> {
                Ok(Outlet {
                    node: v.node,
                    tolerance: value(&v.tolerance)?,
                })
            })
            .collect::<Result<_>>()?,
    })
}

pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::SurfaceProfilePathsFinished { .. })
        && (target.entity_kind != EntityKind::Face
            || target.min_count < 1
            || target.max_count > 256)
    {
        return Err(failure(
            None,
            "finished surface profile paths require count-checked 1..256 source faces",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub(crate) fn direct_params() -> Value {
        json!({"base":crate::program_surface_profile_paths::tests::direct_params(),"interior":null,"junction":null,"endings":[],"outlets":[]})
    }

    pub(crate) fn variant_program() -> Program {
        let mut v =
            serde_json::to_value(crate::program_surface_profile_paths::tests::variant_program())
                .unwrap();
        v["steps"][1]["action"]["operation"] =
            json!({"kind":"surface_profile_paths_finished","params":direct_params()});
        serde_json::from_value(v).unwrap()
    }

    fn ending_program() -> Program {
        let mut v = serde_json::to_value(variant_program()).unwrap();
        v["steps"][0]["action"]["surface"] =
            json!({"kind":"grid","size":[16,16],"divisions":[8,8]});
        v["steps"][1]["action"]["target"]["min_count"] = json!(64);
        v["steps"][1]["action"]["target"]["max_count"] = json!(64);
        let base = &mut v["steps"][1]["action"]["operation"]["params"]["base"];
        base["nodes"][0]["position"] = json!([-2.25, 0.375, 0.]);
        base["nodes"][1]["position"] = json!([2.25, 0.375, 0.]);
        base["section"] = json!({"width":0.625,"floor_width":0.375,"depth":0.25,"wall_profile":[{"offset":0.125,"depth":0.125}],"floor_collar":0.1875,"shoulder_collar":0.25,"max_displacement":0.5});
        serde_json::from_value(v).unwrap()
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
    fn finishing_scalar_compilation_preserves_every_f64_and_checks_targets() {
        let p = variant_program();
        let precise = 0.100000000000123_f64;
        let mut v = direct_params();
        v["base"]["nodes"][0]["position"][0] = json!(precise);
        v["interior"] = json!({"rows":3,"pole":[precise,precise,precise],"guides":[{"boundary_station":0,"control":[precise,precise,precise]}]});
        v["junction"] = json!({"radius":precise,"support_spacing":precise,"pole_offset":[precise,precise],"segments":3});
        v["endings"] = json!([{"node":0,"style":"rounded","length":precise,"tip_width":precise,"depth_fraction":precise,"segments":3}]);
        v["outlets"] = json!([{"node":1,"tolerance":precise}]);
        let expected: SelectionParams = serde_json::from_value(v.clone()).unwrap();
        let encoded = serde_json::to_string(&expected).unwrap();
        assert_eq!(
            serde_json::from_str::<SelectionParams>(&encoded).unwrap(),
            expected
        );
        // Parameter references exercise the same f64 route as literals.
        let replace = |v: &mut Value| {
            fn visit(v: &mut Value) {
                if v.as_f64() == Some(0.100000000000123_f64) {
                    *v = json!({"parameter":"fine"});
                } else if let Some(a) = v.as_array_mut() {
                    for item in a {
                        visit(item);
                    }
                } else if let Some(o) = v.as_object_mut() {
                    for item in o.values_mut() {
                        visit(item);
                    }
                }
            }
            visit(v);
        };
        replace(&mut v);
        let mut p = p;
        p.parameters.insert(
            "fine".into(),
            serde_json::from_value(json!({"value":precise,"min":0.,"max":1.})).unwrap(),
        );
        let params: ProgramParams = serde_json::from_value(v).unwrap();
        let encoded = serde_json::to_string(&params).unwrap();
        assert_eq!(
            serde_json::from_str::<ProgramParams>(&encoded).unwrap(),
            params
        );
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
        target.min_count = 0;
        assert!(validate_targets(&operation, &target).is_err());
        target.min_count = 1;
        target.max_count = 257;
        assert!(validate_targets(&operation, &target).is_err());
    }
    #[test]
    fn authored_path_program_preview_replay_native_regeneration_and_atomic_rejection() {
        let mut p = variant_program();
        let crate::program::Action::Edit {
            operation: Edit::SurfaceProfilePathsFinished { params },
            ..
        } = &mut p.steps[1].action
        else {
            unreachable!()
        };
        params.base.section.width =
            Scalar::Parameter(serde_json::from_value(json!({"parameter":"width"})).unwrap());
        params.base.nodes[1].position[0] =
            Scalar::Parameter(serde_json::from_value(json!({"parameter":"point"})).unwrap());
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        let before = doc.content().clone();
        let command = crate::Command::DefineProgram { program: p };
        let private = doc
            .prepare_commands("paths", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), &before);
        let provenance = private
            .provenance()
            .iter()
            .find(|p| p.program_step.as_deref() == Some("profile"))
            .unwrap();
        assert_eq!(provenance.backend, "test-reference");
        assert!(!provenance.created.is_empty());
        assert!(!provenance.removed.is_empty());
        assert!(!provenance.face_ancestry.is_empty());
        assert!(!provenance.output_roles["profile.walls"].entities.is_empty());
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
        let mut p = ending_program();
        let last = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::SurfaceProfilePathsFinished { params },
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
        let mut params = compile(&params, &p).unwrap();
        params.endings.push(Ending {
            node: 0,
            style: mesh_model::authored_surface_profiles::EndingStyle::Rounded,
            length: 1.5,
            tip_width: 0.625,
            depth_fraction: 0.5,
            segments: 2,
        });
        let params = Box::new(params);
        let before = doc.content().clone();
        let op = crate::SelectionOperation::SurfaceProfilePathsFinished {
            params: params.clone(),
        };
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
        let mut direct = crate::Document::from_json(&doc.to_json().unwrap()).unwrap();
        direct
            .apply_commands(
                "direct-paths",
                vec![crate::Command::Operation {
                    operation: mesh_model::Operation::SurfaceProfilePathsFinished {
                        faces: direct.mesh().faces.keys().copied().collect(),
                        params,
                    },
                    output_prefix: Some("paths".into()),
                }],
                &mut Reference,
            )
            .unwrap();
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
        assert_eq!(doc.content().mesh, direct.content().mesh);
        assert_eq!(
            doc.resolve_selection("$paths.walls").unwrap(),
            direct.resolve_selection("$paths.walls").unwrap()
        );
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
                "missing_index" => params["base"]["paths"][0]["nodes"][1] = json!(99),
                "unused_node" => {
                    params["base"]["nodes"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"position":[0.,1.,0.],"radius":0.}));
                }
                "repeated_node" => params["base"]["paths"][0]["nodes"] = json!([0, 1, 0]),
                _ => params["base"]["paths"]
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
                        operation: mesh_model::Operation::SurfaceProfilePathsFinished {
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
    #[test]
    fn shaped_ending_parameter_regeneration_native_replay_and_atomic_failure() {
        let mut v = serde_json::to_value(ending_program()).unwrap();
        v["parameters"]["ending_length"] = json!({"value":1.5,"min":0.5,"max":5.0});
        v["steps"][1]["action"]["operation"]["params"]["endings"] = json!([{
            "node":0,"style":"rounded","length":{"parameter":"ending_length"},"tip_width":0.625,"depth_fraction":0.5,"segments":2
        }]);
        let p: Program = serde_json::from_value(v).unwrap();
        let command = crate::Command::DefineProgram { program: p };
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        let empty = doc.content().clone();
        let private = doc
            .prepare_commands("shaped", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), &empty);
        assert!(!private.preview().mesh.faces.is_empty());
        doc.commit(private).unwrap();
        assert!(
            doc.apply_commands("shaped", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        let baseline = doc.content().clone();
        let mut reopened = crate::Document::from_json(&doc.to_json().unwrap()).unwrap();
        for d in [&mut doc, &mut reopened] {
            d.apply_commands(
                "longer",
                vec![crate::Command::SetParameters {
                    values: [("ending_length".into(), 1.75)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(doc.content(), reopened.content());
        assert_ne!(doc.content().mesh, baseline.mesh);
        let changed = doc.content().clone();
        let revision = doc.revision();
        assert!(
            doc.apply_commands(
                "too-long",
                vec![crate::Command::SetParameters {
                    values: [("ending_length".into(), 4.0)].into()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &changed);
        assert_eq!(doc.revision(), revision);
        doc.undo().unwrap();
        assert_eq!(doc.content(), &baseline);
        doc.redo().unwrap();
        assert_eq!(doc.content(), &changed);
    }
}
