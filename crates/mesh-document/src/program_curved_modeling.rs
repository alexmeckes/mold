//! Scalar controls for surface-following region and quad-chain modeling.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InsetRing {
    pub width: Scalar,
    pub depth: Scalar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inset {
    pub rings: Vec<InsetRing>,
}
impl Inset {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::inset_surface_region::Params> {
        if !(1..=4).contains(&self.rings.len()) {
            return Err(failure(None, "surface region inset requires 1..4 rings"));
        }
        Ok(mesh_model::inset_surface_region::Params {
            rings: self
                .rings
                .iter()
                .map(|ring| {
                    Ok(mesh_model::inset_surface_region::Ring {
                        width: ring.width.evaluate(p)?,
                        depth: ring.depth.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bevel {
    pub width: Scalar,
    pub profile: Vec<[Scalar; 2]>,
}
impl Bevel {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::quad_chain_bevel::Params> {
        if !(2..=17).contains(&self.profile.len()) {
            return Err(failure(
                None,
                "quad chain bevel requires 2..17 profile points",
            ));
        }
        Ok(mesh_model::quad_chain_bevel::Params {
            width: self.width.evaluate_f64(p)?,
            profile: self
                .profile
                .iter()
                .map(|point| Ok([point[0].evaluate_f64(p)?, point[1].evaluate_f64(p)?]))
                .collect::<Result<_>>()?,
        })
    }
}

pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    let (kind, min, max) = match edit {
        Edit::InsetSurfaceRegion { .. } => (EntityKind::Face, 2, 32),
        Edit::BevelQuadChain { .. } => (EntityKind::Edge, 2, 64),
        _ => return Ok(()),
    };
    if primary.entity_kind != kind || primary.min_count < min || primary.max_count > max {
        return Err(failure(
            None,
            format!("curved modeling requires count-checked {kind:?} within {min}..{max}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
    use serde_json::json;

    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let inset = kind == "inset_surface_region";
        let target = if inset {
            json!({"source":{"kind":"output","step":"grid","role":"faces"},"entity_kind":"face","min_count":2,"max_count":2})
        } else {
            json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-0.0001,-1.51,-0.0001],"max":[0.0001,1.51,0.21],"mode":"contained"}},"entity_kind":"edge","min_count":3,"max_count":3})
        };
        let params = if inset {
            json!({"rings":[{"width":{"parameter":"control"},"depth":-0.025}]})
        } else {
            json!({"width":{"parameter":"control"},"profile":[[1,0],[0.25,0.25],[0,1]]})
        };
        serde_json::from_value(json!({"version":1,"parameters":{"control":{"value":0.1,"min":0.01,"max":0.15}},"steps":[
            {"name":"grid","action":{"kind":"game_surface","surface":{"kind":"grid","size":if inset {[2,1]} else {[2,3]},"divisions":if inset {[2,1]} else {[2,3]}},"origin":[0,0,0],"material":3}},
            {"name":"left","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1.01,-2,-0.01],"max":[-0.99,2,0.01]}},"entity_kind":"vertex","min_count":if inset {2} else {4},"max_count":if inset {2} else {4}},"operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0.2]}}},
            {"name":"right","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0.99,-2,-0.01],"max":[1.01,2,0.01]}},"entity_kind":"vertex","min_count":if inset {2} else {4},"max_count":if inset {2} else {4}},"operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0.2]}}},
            {"name":"result","action":{"kind":"edit","target":target,"operation":{"kind":kind,"params":params}}}
        ]})).unwrap()
    }
    fn role(kind: &str) -> &str {
        if kind == "inset_surface_region" {
            "$result.cap"
        } else {
            "$result.bevel"
        }
    }

    #[test]
    fn curved_modeling_programs_preview_regenerate_replay_history_and_native_continue() {
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            let mut program = variant_program(kind);
            program.parameters.get_mut("control").unwrap().max = 10.;
            let command = Command::DefineProgram { program };
            let mut d = Document::new(PolyMesh::default()).unwrap();
            let before = d.content().clone();
            let prepared = d
                .prepare_commands(kind, vec![command.clone()], &mut Reference)
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), 0);
            let preview = prepared.preview().clone();
            assert!(
                prepared
                    .provenance()
                    .iter()
                    .any(|p| p.program_step.as_deref() == Some("result"))
            );
            d.commit(prepared).unwrap();
            assert_eq!(d.content(), &preview);
            assert!(!d.resolve_selection(role(kind)).unwrap().is_empty());
            assert!(
                d.apply_commands(kind, vec![command], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
            let update = vec![Command::SetParameters {
                values: [("control".into(), 0.125)].into(),
            }];
            for doc in [&mut d, &mut reopened] {
                doc.apply_commands("update", update.clone(), &mut Reference)
                    .unwrap();
                assert_ne!(doc.mesh().vertices, preview.mesh.vertices);
                assert!(!doc.resolve_selection(role(kind)).unwrap().is_empty());
            }
            assert_eq!(d.content(), reopened.content());
            let revision = reopened.revision();
            let content = reopened.content().clone();
            assert!(
                reopened
                    .apply_commands(
                        "invalid_parameter",
                        vec![Command::SetParameters {
                            values: [("control".into(), 10.)].into(),
                        }],
                        &mut Reference
                    )
                    .is_err()
            );
            assert_eq!(reopened.revision(), revision);
            assert_eq!(reopened.content(), &content);
            let changed = d.content().clone();
            d.undo().unwrap();
            assert_eq!(d.content(), &preview);
            d.redo().unwrap();
            assert_eq!(d.content(), &changed);
        }
    }

    #[test]
    fn named_selection_curved_modeling_preview_commit_and_undo() {
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            let mut p = variant_program(kind);
            let result = p.steps.pop().unwrap();
            let crate::program::Action::Edit { target, operation } = result.action else {
                unreachable!()
            };
            let mut d = Document::new(PolyMesh::default()).unwrap();
            d.apply_commands(
                "base",
                vec![
                    Command::DefineProgram { program: p.clone() },
                    Command::BakeProgram {},
                ],
                &mut Reference,
            )
            .unwrap();
            let operation = match operation {
                Edit::InsetSurfaceRegion { params } => {
                    crate::SelectionOperation::InsetSurfaceRegion {
                        params: params.compile(&p).unwrap(),
                    }
                }
                Edit::BevelQuadChain { params } => crate::SelectionOperation::BevelQuadChain {
                    params: params.compile(&p).unwrap(),
                },
                _ => unreachable!(),
            };
            let commands = vec![
                Command::SetSelection {
                    name: "source".into(),
                    selection: target.resolve(d.content(), "result").unwrap(),
                },
                Command::ApplyToSelection {
                    name: "source".into(),
                    operation,
                    output_prefix: Some("result".into()),
                },
            ];
            let before = d.content().clone();
            let prepared = d
                .prepare_commands("model", commands, &mut Reference)
                .unwrap();
            assert_eq!(d.content(), &before);
            d.commit(prepared).unwrap();
            assert!(!d.resolve_selection(role(kind)).unwrap().is_empty());
            assert_eq!(
                Document::from_json(&d.to_json().unwrap())
                    .unwrap()
                    .content(),
                d.content()
            );
            d.undo().unwrap();
            assert_eq!(d.content(), &before);
        }
    }

    #[test]
    fn curved_targets_resolve_again_when_upstream_counts_change() {
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            let p = variant_program(kind);
            let mut d = Document::new(PolyMesh::default()).unwrap();
            d.apply_commands(
                "initial",
                vec![Command::DefineProgram { program: p.clone() }],
                &mut Reference,
            )
            .unwrap();
            let previous_count = d.resolve_selection(role(kind)).unwrap().len();
            let mut changed = serde_json::to_value(p).unwrap();
            let count = 4;
            for rail in 1..=2 {
                let rail_count = if kind == "inset_surface_region" { 3 } else { 5 };
                changed["steps"][rail]["action"]["target"]["min_count"] = json!(rail_count);
                changed["steps"][rail]["action"]["target"]["max_count"] = json!(rail_count);
            }
            changed["steps"][0]["action"]["surface"]["divisions"] =
                if kind == "inset_surface_region" {
                    json!([2, 2])
                } else {
                    json!([2, 4])
                };
            if kind == "inset_surface_region" {
                // Keep physical edge lengths above the authored width bound.
                changed["steps"][0]["action"]["surface"]["size"] = json!([2, 2]);
            }
            changed["steps"][3]["action"]["target"]["min_count"] = json!(count);
            changed["steps"][3]["action"]["target"]["max_count"] = json!(count);
            d.apply_commands(
                "replace",
                vec![Command::ReplaceProgram {
                    program: serde_json::from_value(changed).unwrap(),
                }],
                &mut Reference,
            )
            .unwrap();
            assert!(!d.resolve_selection(role(kind)).unwrap().is_empty());
            if kind == "inset_surface_region" {
                assert_eq!(d.resolve_selection(role(kind)).unwrap().len(), 4);
            } else {
                assert!(d.resolve_selection(role(kind)).unwrap().len() > previous_count);
            }
        }
    }

    #[test]
    fn geometric_scalars_compile_without_rounding_bevel_controls() {
        let p = variant_program("inset_surface_region");
        let value = json!({"parameter":"control","scale":0.25});
        let inset: Inset =
            serde_json::from_value(json!({"rings":[{"width":value,"depth":value}]})).unwrap();
        assert_eq!(inset.compile(&p).unwrap().rings[0].width, 0.025);
        assert_eq!(inset.compile(&p).unwrap().rings[0].depth, 0.025);
        let bevel: Bevel =
            serde_json::from_value(json!({"width":value,"profile":[[1,0],[value,value],[0,1]]}))
                .unwrap();
        assert_eq!(bevel.compile(&p).unwrap().width, 0.025);
        assert_eq!(bevel.compile(&p).unwrap().profile[1], [0.025; 2]);
        let precise:Bevel = serde_json::from_value(json!({"width":0.100000000000123,"profile":[[1,0],[0.200000000000123,0.300000000000123],[0,1]]})).unwrap();
        assert_eq!(precise.compile(&p).unwrap().width, 0.100000000000123);
        assert_eq!(
            precise.compile(&p).unwrap().profile[1],
            [0.200000000000123, 0.300000000000123]
        );
    }

    #[test]
    fn curved_target_kind_counts_dependencies_and_late_failures_are_atomic() {
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            for mode in 0..5 {
                let mut p = serde_json::to_value(variant_program(kind)).unwrap();
                let target = &mut p["steps"][3]["action"]["target"];
                match mode {
                    0 => target["entity_kind"] = json!("vertex"),
                    1 => target["min_count"] = json!(0),
                    2 => {
                        target["min_count"] = json!(33);
                        target["max_count"] = json!(65);
                    }
                    3 => target["source"] = json!({"kind":"output","step":"future","role":"faces"}),
                    _ => {
                        if kind == "inset_surface_region" {
                            p["steps"][3]["action"]["operation"]["params"]["rings"][0]["width"] =
                                json!(10);
                        } else {
                            p["steps"][3]["action"]["operation"]["params"]["width"] = json!(10);
                        }
                    }
                }
                let mut d = Document::new(PolyMesh::default()).unwrap();
                let before = d.content().clone();
                assert!(
                    d.apply_commands(
                        "bad",
                        vec![Command::DefineProgram {
                            program: serde_json::from_value(p).unwrap()
                        }],
                        &mut Reference
                    )
                    .is_err(),
                    "{kind} mode {mode}"
                );
                assert_eq!(d.content(), &before);
                assert_eq!(d.revision(), 0);
            }
        }
    }
}
