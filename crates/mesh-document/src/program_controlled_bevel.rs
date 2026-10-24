//! Controlled bevel parameters retain authored f64 controls and semantic anchors.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StationAnchor<T, S> {
    Distance { distance: S },
    Vertex { vertex: T },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WidthStation<T, S> {
    pub anchor: StationAnchor<T, S>,
    pub width: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WidthControl<T, S> {
    Constant {
        width: S,
    },
    Stations {
        stations: Vec<WidthStation<T, S>>,
        interpolation: mesh_model::controlled_quad_bevel::Interpolation,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EndControl<S> {
    Taper { start_length: S, end_length: S },
    Capped,
    QuadTransition { start_length: S, end_length: S },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Controlled<T, S> {
    pub profile: Vec<[S; 2]>,
    pub width: WidthControl<T, S>,
    pub ends: EndControl<S>,
}
pub type SelectionControlled = Controlled<String, f64>;
pub type ProgramControlled = Controlled<Target, Scalar>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Corner {
    pub width: Scalar,
    pub profile: Vec<[Scalar; 2]>,
    pub junction: mesh_model::quad_corner_bevel::Junction,
}
impl Corner {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::quad_corner_bevel::Params> {
        check_profile(&self.profile)?;
        Ok(mesh_model::quad_corner_bevel::Params {
            width: self.width.evaluate_f64(p)?,
            profile: compile_profile(&self.profile, p)?,
            junction: self.junction,
        })
    }
}
fn check_profile<T>(profile: &[[T; 2]]) -> Result<()> {
    if !(2..=17).contains(&profile.len()) {
        return Err(failure(
            None,
            "controlled bevel requires 2..17 profile samples",
        ));
    }
    Ok(())
}
fn compile_profile(profile: &[[Scalar; 2]], p: &Program) -> Result<Vec<[f64; 2]>> {
    profile
        .iter()
        .map(|v| Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?]))
        .collect()
}

pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let mut dependencies = vec![];
    let (min, max) = match edit {
        Edit::BevelQuadChainControlled { params } => {
            if let WidthControl::Stations { stations, .. } = &params.width {
                for station in stations {
                    if let StationAnchor::Vertex { vertex } = &station.anchor {
                        if vertex.entity_kind != EntityKind::Vertex
                            || vertex.min_count != 1
                            || vertex.max_count != 1
                        {
                            return Err(failure(
                                None,
                                "bevel station anchors require an exactly-one-vertex target",
                            ));
                        }
                        dependencies.push(vertex);
                    }
                }
            }
            (2, 64)
        }
        Edit::BevelQuadCorner { .. } => (2, 2),
        _ => return Ok(dependencies),
    };
    if primary.entity_kind != EntityKind::Edge || primary.min_count < min || primary.max_count > max
    {
        return Err(failure(
            None,
            format!("controlled bevel requires {min}..{max} count-checked edges"),
        ));
    }
    Ok(dependencies)
}

pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    if let (
        Edit::BevelQuadChainControlled { params },
        SelectionOperation::BevelQuadChainControlled { params: out },
    ) = (edit, compiled)
        && let (
            WidthControl::Stations { stations, .. },
            WidthControl::Stations {
                stations: results, ..
            },
        ) = (&params.width, &mut out.width)
    {
        for (i, (station, result)) in stations.iter().zip(results).enumerate() {
            if let (StationAnchor::Vertex { vertex: target }, StationAnchor::Vertex { vertex }) =
                (&station.anchor, &mut result.anchor)
            {
                let selected = target.resolve(c, step)?;
                let name = format!("controlled_bevel:{step}:station:{i}");
                c.selections.insert(name.clone(), selected);
                *vertex = name;
            }
        }
    }
    Ok(())
}

impl ProgramControlled {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionControlled> {
        check_profile(&self.profile)?;
        let width = match &self.width {
            WidthControl::Constant { width } => WidthControl::Constant {
                width: width.evaluate_f64(p)?,
            },
            WidthControl::Stations {
                stations,
                interpolation,
            } => {
                if !(2..=64).contains(&stations.len()) {
                    return Err(failure(
                        None,
                        "controlled bevel requires 2..64 width stations",
                    ));
                }
                WidthControl::Stations {
                    interpolation: *interpolation,
                    stations: stations
                        .iter()
                        .map(|s| {
                            Ok(WidthStation {
                                anchor: match &s.anchor {
                                    StationAnchor::Distance { distance } => {
                                        StationAnchor::Distance {
                                            distance: distance.evaluate_f64(p)?,
                                        }
                                    }
                                    StationAnchor::Vertex { .. } => StationAnchor::Vertex {
                                        vertex: String::new(),
                                    },
                                },
                                width: s.width.evaluate_f64(p)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                }
            }
        };
        let ends = match &self.ends {
            EndControl::Taper {
                start_length,
                end_length,
            } => EndControl::Taper {
                start_length: start_length.evaluate_f64(p)?,
                end_length: end_length.evaluate_f64(p)?,
            },
            EndControl::Capped => EndControl::Capped,
            EndControl::QuadTransition {
                start_length,
                end_length,
            } => EndControl::QuadTransition {
                start_length: start_length.evaluate_f64(p)?,
                end_length: end_length.evaluate_f64(p)?,
            },
        };
        Ok(SelectionControlled {
            profile: compile_profile(&self.profile, p)?,
            width,
            ends,
        })
    }
}
impl SelectionControlled {
    pub(crate) fn resolve(&self, c: &Content) -> Result<mesh_model::controlled_quad_bevel::Params> {
        use mesh_model::controlled_quad_bevel as model;
        let width = match &self.width {
            WidthControl::Constant { width } => model::WidthControl::Constant { width: *width },
            WidthControl::Stations {
                stations,
                interpolation,
            } => model::WidthControl::Stations {
                interpolation: *interpolation,
                stations: stations
                    .iter()
                    .map(|s| {
                        Ok(model::WidthStation {
                            anchor: match &s.anchor {
                                StationAnchor::Distance { distance } => {
                                    model::StationAnchor::Distance {
                                        distance: *distance,
                                    }
                                }
                                StationAnchor::Vertex { vertex } => {
                                    let selected = crate::resolve(c, vertex)?;
                                    let [EntityRef::Vertex(vertex)] = selected.entities.as_slice()
                                    else {
                                        return Err(DocumentError::Invalid(
                                            "bevel station anchor requires exactly one vertex"
                                                .into(),
                                        ));
                                    };
                                    model::StationAnchor::Vertex { vertex: *vertex }
                                }
                            },
                            width: s.width,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
        };
        let ends = match self.ends {
            EndControl::Taper {
                start_length,
                end_length,
            } => model::EndControl::Taper {
                start_length,
                end_length,
            },
            EndControl::Capped => model::EndControl::Capped,
            EndControl::QuadTransition {
                start_length,
                end_length,
            } => model::EndControl::QuadTransition {
                start_length,
                end_length,
            },
        };
        Ok(model::Params {
            profile: self.profile.clone(),
            width,
            ends,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
    use serde_json::{Value, json};
    pub(crate) struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }
    pub(crate) fn direct_params(kind: &str) -> Value {
        if kind == "bevel_quad_corner" {
            json!({"width":0.1,"profile":[[1,0],[0.25,0.25],[0,1]],"junction":"miter"})
        } else {
            json!({"width":{"kind":"constant","width":0.1},"profile":[[1,0],[0.25,0.25],[0,1]],"ends":{"kind":"taper","start_length":1,"end_length":1}})
        }
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let mut p = serde_json::to_value(crate::program_curved_modeling::tests::variant_program(
            "bevel_quad_chain",
        ))
        .unwrap();
        let mut params = direct_params(kind);
        if kind == "bevel_quad_corner" {
            params["width"] = json!({"parameter":"control"});
            // Four-quad star, with exactly the two positive-coordinate radial edges selected.
            p["steps"][0]["action"]["surface"]["size"] = json!([2, 2]);
            p["steps"][0]["action"]["surface"]["divisions"] = json!([2, 2]);
            for index in 1..=2 {
                p["steps"][index]["action"]["target"]["min_count"] = json!(3);
                p["steps"][index]["action"]["target"]["max_count"] = json!(3);
            }
            let arm = |max| json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-0.0001,-0.0001,-0.0001],"max":max,"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
            p["steps"][3]["action"]["target"] = json!({"source":{"kind":"union","targets":[arm([1.0001,0.0001,0.21]),arm([0.0001,1.0001,0.21])]},"entity_kind":"edge","min_count":2,"max_count":2});
        } else {
            params["width"]["width"] = json!({"parameter":"control"});
        }
        p["steps"][3]["action"]["operation"] = json!({"kind":kind,"params":params});
        serde_json::from_value(p).unwrap()
    }

    #[test]
    fn controlled_bevel_programs_preview_commit_regenerate_replay_native_and_rollback() {
        for kind in ["bevel_quad_chain_controlled", "bevel_quad_corner"] {
            let mut program = variant_program(kind);
            program.parameters.get_mut("control").unwrap().max = 10.;
            program.parameters.get_mut("control").unwrap().value = 0.100000000000123;
            let command = Command::DefineProgram { program };
            let mut document = Document::new(PolyMesh::default()).unwrap();
            let before = document.content().clone();
            let prepared = document
                .prepare_commands(kind, vec![command.clone()], &mut Reference)
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_eq!(document.content(), &before);
            assert_eq!(document.revision(), 0);
            assert!(
                prepared
                    .provenance()
                    .iter()
                    .any(|p| p.program_step.as_deref() == Some("result"))
            );
            let preview = prepared.preview().clone();
            document.commit(prepared).unwrap();
            assert_eq!(document.content(), &preview);
            assert!(
                !document
                    .resolve_selection("$result.bevel")
                    .unwrap()
                    .is_empty()
            );
            assert!(
                document
                    .apply_commands(kind, vec![command], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
            for d in [&mut document, &mut reopened] {
                d.apply_commands(
                    "update",
                    vec![Command::SetParameters {
                        values: [("control".into(), 0.125)].into(),
                    }],
                    &mut Reference,
                )
                .unwrap();
                assert_ne!(d.mesh().vertices, preview.mesh.vertices);
            }
            assert_eq!(document.content(), reopened.content());
            let revision = reopened.revision();
            let content = reopened.content().clone();
            assert!(
                reopened
                    .apply_commands(
                        "bad",
                        vec![Command::SetParameters {
                            values: [("control".into(), 10.)].into()
                        }],
                        &mut Reference
                    )
                    .is_err()
            );
            assert_eq!(reopened.revision(), revision);
            assert_eq!(reopened.content(), &content);
            document.undo().unwrap();
            assert_eq!(document.content(), &preview);
            document.redo().unwrap();
            assert_eq!(document.content(), &content);
        }
    }
    #[test]
    fn named_controlled_bevel_selection_preview_commit_and_native() {
        for kind in ["bevel_quad_chain_controlled", "bevel_quad_corner"] {
            let mut p = variant_program(kind);
            let result = p.steps.pop().unwrap();
            let crate::program::Action::Edit { target, operation } = result.action else {
                unreachable!()
            };
            let mut document = Document::new(PolyMesh::default()).unwrap();
            document
                .apply_commands(
                    "base",
                    vec![
                        Command::DefineProgram { program: p.clone() },
                        Command::BakeProgram {},
                    ],
                    &mut Reference,
                )
                .unwrap();
            let compiled = match operation {
                Edit::BevelQuadChainControlled { params } => {
                    SelectionOperation::BevelQuadChainControlled {
                        params: params.compile(&p).unwrap(),
                    }
                }
                Edit::BevelQuadCorner { params } => SelectionOperation::BevelQuadCorner {
                    params: params.compile(&p).unwrap(),
                },
                _ => unreachable!(),
            };
            let commands = vec![
                Command::SetSelection {
                    name: "source".into(),
                    selection: target.resolve(document.content(), "result").unwrap(),
                },
                Command::ApplyToSelection {
                    name: "source".into(),
                    operation: compiled,
                    output_prefix: Some("result".into()),
                },
            ];
            let before = document.content().clone();
            let prepared = document
                .prepare_commands("bevel", commands, &mut Reference)
                .unwrap();
            assert_eq!(document.content(), &before);
            document.commit(prepared).unwrap();
            assert!(
                !document
                    .resolve_selection("$result.bevel")
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                Document::from_json(&document.to_json().unwrap())
                    .unwrap()
                    .content(),
                document.content()
            );
        }
    }
    fn vertex_target(y: f64) -> Value {
        json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-0.0001,y-0.0001,-0.0001],"max":[0.0001,y+0.0001,0.0001]}},"entity_kind":"vertex","min_count":1,"max_count":1})
    }
    fn station_program() -> Program {
        let mut p = serde_json::to_value(variant_program("bevel_quad_chain_controlled")).unwrap();
        p["steps"][3]["action"]["operation"]["params"]["width"] = json!({"kind":"stations","interpolation":"smooth_step","stations":[
            {"anchor":{"kind":"vertex","vertex":vertex_target(-1.5)},"width":{"parameter":"control"}},
            {"anchor":{"kind":"vertex","vertex":vertex_target(1.5)},"width":0.15}
        ]});
        serde_json::from_value(p).unwrap()
    }
    #[test]
    fn semantic_station_targets_resolve_again_and_invalid_dependencies_rollback() {
        let p = station_program();
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "initial",
                vec![Command::DefineProgram { program: p.clone() }],
                &mut Reference,
            )
            .unwrap();
        assert!(
            !document
                .resolve_selection("$result.vertices.width_stations")
                .unwrap()
                .is_empty()
        );
        let mut changed = serde_json::to_value(p.clone()).unwrap();
        changed["steps"][0]["action"]["surface"]["divisions"] = json!([2, 4]);
        for i in 1..=2 {
            changed["steps"][i]["action"]["target"]["min_count"] = json!(5);
            changed["steps"][i]["action"]["target"]["max_count"] = json!(5);
        }
        changed["steps"][3]["action"]["target"]["min_count"] = json!(4);
        changed["steps"][3]["action"]["target"]["max_count"] = json!(4);
        document
            .apply_commands(
                "replace",
                vec![Command::ReplaceProgram {
                    program: serde_json::from_value(changed).unwrap(),
                }],
                &mut Reference,
            )
            .unwrap();
        assert!(
            !document
                .resolve_selection("$result.vertices.width_stations")
                .unwrap()
                .is_empty()
        );
        for mode in 0..4 {
            let mut bad = serde_json::to_value(p.clone()).unwrap();
            let target = &mut bad["steps"][3]["action"]["operation"]["params"]["width"]["stations"]
                [0]["anchor"]["vertex"];
            match mode {
                0 => target["entity_kind"] = json!("edge"),
                1 => target["max_count"] = json!(2),
                2 => {
                    target["source"] =
                        json!({"kind":"output","step":"future","role":"vertices.created"})
                }
                _ => target["source"]["query"]["min"] = json!([100, 100, 100]),
            }
            let before = document.content().clone();
            let revision = document.revision();
            assert!(
                document
                    .apply_commands(
                        format!("bad-{mode}"),
                        vec![Command::ReplaceProgram {
                            program: serde_json::from_value(bad).unwrap()
                        }],
                        &mut Reference
                    )
                    .is_err()
            );
            assert_eq!(document.content(), &before);
            assert_eq!(document.revision(), revision);
        }
    }
    #[test]
    fn every_float_control_compiles_as_f64_and_roundtrips() {
        let p = variant_program("bevel_quad_chain_controlled");
        let precise = 0.100000000000123;
        let params: ProgramControlled = serde_json::from_value(json!({"profile":[[1,0],[precise,precise],[0,1]],"width":{"kind":"stations","interpolation":"linear","stations":[{"anchor":{"kind":"distance","distance":precise},"width":precise},{"anchor":{"kind":"distance","distance":{"parameter":"control","scale":2}},"width":{"parameter":"control"}}]},"ends":{"kind":"quad_transition","start_length":precise,"end_length":{"parameter":"control"}}})).unwrap();
        let compiled = params.compile(&p).unwrap();
        assert_eq!(compiled.profile[1], [precise; 2]);
        let WidthControl::Stations { stations, .. } = &compiled.width else {
            unreachable!()
        };
        assert_eq!(stations[0].width.to_bits(), precise.to_bits());
        assert_eq!(
            stations[0].anchor,
            StationAnchor::Distance { distance: precise }
        );
        assert_eq!(stations[1].width, 0.1);
        assert_eq!(
            serde_json::from_str::<SelectionControlled>(&serde_json::to_string(&compiled).unwrap())
                .unwrap(),
            compiled
        );
    }
}
