//! Lossless scalar controls for connected bevels and station insertion.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stations {
    pub distances: Vec<Scalar>,
}
impl Stations {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::quad_chain_stations::Params> {
        if !(1..=64).contains(&self.distances.len()) {
            return Err(failure(None, "station insertion requires 1..64 distances"));
        }
        Ok(mesh_model::quad_chain_stations::Params {
            distances: self
                .distances
                .iter()
                .map(|v| v.evaluate_f64(p))
                .collect::<Result<_>>()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Terminated<T, S> {
    pub width: S,
    pub profile: Vec<[S; 2]>,
    pub start_length: S,
    pub end_length: S,
    pub start_poles: Vec<Pole<T, S>>,
    pub end_poles: Vec<Pole<T, S>>,
}
pub use mesh_model::terminated_quad_bevel::Pole;
pub type SelectionTerminated = Terminated<String, f64>;
pub type ProgramTerminated = Terminated<Target, Scalar>;
impl ProgramTerminated {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionTerminated> {
        if !(3..=17).contains(&self.profile.len())
            || self.profile.len().is_multiple_of(2)
            || self.start_poles.len() > 7
            || self.end_poles.len() > 7
        {
            return Err(failure(
                None,
                "terminated bevel requires odd 3..17 profile samples and at most seven poles per end",
            ));
        }
        let compile_poles = |poles: &[Pole<Target, Scalar>]| {
            poles
                .iter()
                .map(|pole| {
                    Ok(match pole {
                        Pole::Distance(v) => Pole::Distance(v.evaluate_f64(p)?),
                        Pole::Vertex { .. } => Pole::Vertex {
                            vertex: String::new(),
                        },
                    })
                })
                .collect::<Result<Vec<_>>>()
        };
        Ok(SelectionTerminated {
            width: self.width.evaluate_f64(p)?,
            profile: self
                .profile
                .iter()
                .map(|v| Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?]))
                .collect::<Result<_>>()?,
            start_length: self.start_length.evaluate_f64(p)?,
            end_length: self.end_length.evaluate_f64(p)?,
            start_poles: compile_poles(&self.start_poles)?,
            end_poles: compile_poles(&self.end_poles)?,
        })
    }
}
impl SelectionTerminated {
    pub(crate) fn resolve(&self, c: &Content) -> Result<mesh_model::terminated_quad_bevel::Params> {
        let resolve_poles = |poles: &[Pole<String, f64>]| {
            poles
                .iter()
                .map(|pole| {
                    Ok(match pole {
                        Pole::Distance(distance) => Pole::Distance(*distance),
                        Pole::Vertex { vertex } => {
                            let selected = crate::resolve(c, vertex)?;
                            let [EntityRef::Vertex(vertex)] = selected.entities.as_slice() else {
                                return Err(DocumentError::Invalid(
                                    "termination pole anchor requires exactly one vertex".into(),
                                ));
                            };
                            Pole::Vertex { vertex: *vertex }
                        }
                    })
                })
                .collect::<Result<Vec<_>>>()
        };
        Ok(mesh_model::terminated_quad_bevel::Params {
            width: self.width,
            profile: self.profile.clone(),
            start_length: self.start_length,
            end_length: self.end_length,
            start_poles: resolve_poles(&self.start_poles)?,
            end_poles: resolve_poles(&self.end_poles)?,
        })
    }
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    let mut out = vec![];
    if let Edit::BevelQuadChainTerminated { params } = edit {
        for pole in params.start_poles.iter().chain(&params.end_poles) {
            if let Pole::Vertex { vertex } = pole {
                if vertex.entity_kind != EntityKind::Vertex
                    || vertex.min_count != 1
                    || vertex.max_count != 1
                {
                    return Err(failure(
                        None,
                        "termination pole anchors require an exactly-one-vertex target",
                    ));
                }
                out.push(vertex);
            }
        }
    }
    Ok(out)
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    if let (
        Edit::BevelQuadChainTerminated { params },
        SelectionOperation::BevelQuadChainTerminated { params: out },
    ) = (edit, compiled)
    {
        for (side, (poles, results)) in [
            (&params.start_poles, &mut out.start_poles),
            (&params.end_poles, &mut out.end_poles),
        ]
        .into_iter()
        .enumerate()
        {
            for (i, (pole, result)) in poles.iter().zip(results).enumerate() {
                if let (Pole::Vertex { vertex: target }, Pole::Vertex { vertex }) = (pole, result) {
                    let selected = target.resolve(c, step)?;
                    let name = format!("terminated_bevel:{step}:pole:{side}:{i}");
                    c.selections.insert(name.clone(), selected);
                    *vertex = name;
                }
            }
        }
    }
    Ok(())
}
pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    let (min, max) = match edit {
        Edit::InsertQuadChainStations { .. } | Edit::BevelQuadChainTerminated { .. } => (2, 64),
        Edit::BevelQuadChainsConnected { .. } => (4, 64),
        _ => return Ok(()),
    };
    if primary.entity_kind != EntityKind::Edge || primary.min_count < min || primary.max_count > max
    {
        return Err(failure(
            None,
            format!("connected curved bevels require count-checked edges within {min}..{max}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
    use serde_json::{Value, json};
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    pub(crate) fn direct_params(kind: &str) -> Value {
        match kind {
            "insert_quad_chain_stations" => json!({"distances":[0.25,1.5]}),
            "bevel_quad_chains_connected" => {
                json!({"width":0.15,"profile":[[1,0],[0.25,0.25],[0,1]],"junction":"patch"})
            }
            _ => {
                json!({"width":0.15,"profile":[[1,0],[0.5625,0.0625],[0.25,0.25],[0.0625,0.5625],[0,1]],"start_length":4.,"end_length":4.,"start_poles":[2.],"end_poles":[2.]})
            }
        }
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let connected = kind == "bevel_quad_chains_connected";
        let target = |min: Value, max: Value, n: usize| json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":min,"max":max,"mode":"contained"}},"entity_kind":"edge","min_count":n,"max_count":n});
        let target = if connected {
            json!({"source":{"kind":"union","targets":[target(json!([0,-0.001,-0.001]),json!([3,0.001,0.001]),3),target(json!([-0.001,0,-0.001]),json!([0.001,3,0.001]),3)]},"entity_kind":"edge","min_count":6,"max_count":6})
        } else {
            target(
                json!([-0.001, -8.001, -0.001]),
                json!([0.001, 8.001, 0.001]),
                16,
            )
        };
        let mut params = direct_params(kind);
        if kind == "insert_quad_chain_stations" {
            params["distances"][0] = json!({"parameter":"control"});
        } else {
            params["width"] = json!({"parameter":"control"});
        }
        serde_json::from_value(json!({"version":1,"parameters":{"control":{"value":0.15,"min":0.01,"max":10.}},"steps":[
            {"name":"grid","action":{"kind":"game_surface","surface":{"kind":"grid","size":if connected {[8,8]} else {[4,16]},"divisions":if connected {[8,8]} else {[2,16]}},"origin":[0,0,0],"material":3}},
            {"name":"result","action":{"kind":"edit","target":target,"operation":{"kind":kind,"params":params}}}
        ]})).unwrap()
    }
    fn role(kind: &str) -> &str {
        if kind == "insert_quad_chain_stations" {
            "$result.edges.chain"
        } else {
            "$result.bevel"
        }
    }
    #[test]
    fn connected_bevel_programs_regenerate_preview_replay_native_and_fail_atomically() {
        for kind in [
            "insert_quad_chain_stations",
            "bevel_quad_chains_connected",
            "bevel_quad_chain_terminated",
        ] {
            let program = variant_program(kind);
            let command = Command::DefineProgram {
                program: program.clone(),
            };
            let mut d = Document::new(PolyMesh::default()).unwrap();
            let before = d.content().clone();
            let prepared = d
                .prepare_commands(kind, vec![command.clone()], &mut Reference)
                .unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!(d.content(), &before);
            d.commit(prepared).unwrap();
            assert!(!d.resolve_selection(role(kind)).unwrap().is_empty());
            assert!(
                d.apply_commands(kind, vec![command], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
            for doc in [&mut d, &mut reopened] {
                doc.apply_commands(
                    "update",
                    vec![Command::SetParameters {
                        values: [("control".into(), 0.2)].into(),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            assert_eq!(d.content(), reopened.content());
            let current = d.content().clone();
            d.undo().unwrap();
            d.redo().unwrap();
            assert_eq!(d.content(), &current);
            let rev = d.revision();
            assert!(
                d.apply_commands(
                    "bad",
                    vec![Command::SetParameters {
                        values: [("control".into(), 10.)].into()
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &current);
            assert_eq!(d.revision(), rev);
            let mut bad = serde_json::to_value(program).unwrap();
            bad["steps"][1]["action"]["target"]["max_count"] = json!(65);
            assert!(
                d.apply_commands(
                    "bad-count",
                    vec![Command::ReplaceProgram {
                        program: serde_json::from_value(bad).unwrap()
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &current);
        }
    }
    #[test]
    fn named_selection_operations_resolve_and_roundtrip() {
        for kind in [
            "insert_quad_chain_stations",
            "bevel_quad_chains_connected",
            "bevel_quad_chain_terminated",
        ] {
            let mut program = variant_program(kind);
            let action = program.steps.pop().unwrap().action;
            let crate::program::Action::Edit { target, .. } = action else {
                unreachable!()
            };
            let mut d = Document::new(PolyMesh::default()).unwrap();
            d.apply_commands(
                "grid",
                vec![Command::DefineProgram { program }, Command::BakeProgram {}],
                &mut Reference,
            )
            .unwrap();
            let selection = target.resolve(d.content(), "source").unwrap();
            let op =
                serde_json::from_value(json!({"kind":kind,"params":direct_params(kind)})).unwrap();
            d.apply_commands(
                "edit",
                vec![
                    Command::SetSelection {
                        name: "source".into(),
                        selection,
                    },
                    Command::ApplyToSelection {
                        name: "source".into(),
                        operation: op,
                        output_prefix: Some("result".into()),
                    },
                ],
                &mut Reference,
            )
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert!(!d.resolve_selection(role(kind)).unwrap().is_empty());
            assert_eq!(
                Document::from_json(&d.to_json().unwrap())
                    .unwrap()
                    .content(),
                d.content()
            );
        }
    }
    #[test]
    fn every_authored_scalar_is_lossless_f64() {
        let p = variant_program("insert_quad_chain_stations");
        let v = 0.100000000000123;
        let stations: Stations =
            serde_json::from_value(json!({"distances":[v,{"parameter":"control"}]})).unwrap();
        assert_eq!(stations.compile(&p).unwrap().distances, vec![v, 0.15]);
        let terminated:ProgramTerminated=serde_json::from_value(json!({"width":v,"profile":[[1,0],[v,v],[0,1]],"start_length":v,"end_length":v,"start_poles":[v],"end_poles":[v]})).unwrap();
        let out = terminated.compile(&p).unwrap();
        assert_eq!(out.width, v);
        assert_eq!(out.profile[1], [v; 2]);
        assert_eq!(out.start_length, v);
        assert_eq!(out.end_length, v);
        assert_eq!(out.start_poles, vec![Pole::Distance(v)]);
        assert_eq!(out.end_poles, vec![Pole::Distance(v)]);
        assert_eq!(
            serde_json::from_str::<SelectionTerminated>(&serde_json::to_string(&out).unwrap())
                .unwrap(),
            out
        );
    }
    fn inserted_pole_program() -> Program {
        let mut p = serde_json::to_value(variant_program("bevel_quad_chain_terminated")).unwrap();
        p["parameters"]["station"] = json!({"value":2.100000000123,"min":2.05,"max":2.2});
        let result = p["steps"].as_array_mut().unwrap().pop().unwrap();
        let source = result["action"]["target"].clone();
        p["steps"].as_array_mut().unwrap().push(json!({"name":"stations","action":{"kind":"edit","target":source,"operation":{"kind":"insert_quad_chain_stations","params":{"distances":[{"parameter":"station"},13.900000000123]}}}}));
        let mut result = result;
        result["action"]["target"] = json!({"source":{"kind":"output","step":"stations","role":"edges.chain"},"entity_kind":"edge","min_count":18,"max_count":18});
        for (side, role) in [
            ("start_poles", "vertices.station_0"),
            ("end_poles", "vertices.station_1"),
        ] {
            result["action"]["operation"]["params"][side] = json!([{"vertex":{"source":{"kind":"output","step":"stations","role":role},"entity_kind":"vertex","min_count":1,"max_count":1}}]);
        }
        p["steps"].as_array_mut().unwrap().push(result);
        serde_json::from_value(p).unwrap()
    }
    #[test]
    fn semantic_poles_consume_non_dyadic_insertions_and_resolve_again_on_regeneration() {
        let p = inserted_pole_program();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "semantic",
            vec![Command::DefineProgram { program: p.clone() }],
            &mut Reference,
        )
        .unwrap();
        assert_eq!(
            d.resolve_selection("$result.vertices.poles_five")
                .unwrap()
                .len(),
            2
        );
        let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        for doc in [&mut d, &mut reopened] {
            doc.apply_commands(
                "regenerate-station",
                vec![Command::SetParameters {
                    values: [("station".into(), 2.150000000321)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(d.content(), reopened.content());
        for mode in 0..4 {
            let mut bad = serde_json::to_value(&p).unwrap();
            let anchor =
                &mut bad["steps"][2]["action"]["operation"]["params"]["start_poles"][0]["vertex"];
            match mode {
                0 => anchor["max_count"] = json!(2),
                1 => anchor["entity_kind"] = json!("edge"),
                2 => anchor["source"]["step"] = json!("future"),
                _ => anchor["source"]["role"] = json!("vertices.inserted"),
            }
            let before = d.content().clone();
            let revision = d.revision();
            assert!(
                d.apply_commands(
                    format!("bad-anchor-{mode}"),
                    vec![Command::ReplaceProgram {
                        program: serde_json::from_value(bad).unwrap()
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), revision);
        }
        // The old numeric path remains deliberately strict: original authored
        // insertion distance differs from the newly represented f32 arclength.
        let mut numeric = serde_json::to_value(&p).unwrap();
        numeric["steps"][2]["action"]["operation"]["params"]["start_poles"] =
            json!([2.100000000123]);
        let before = d.content().clone();
        assert!(
            d.apply_commands(
                "numeric-does-not-snap",
                vec![Command::ReplaceProgram {
                    program: serde_json::from_value(numeric).unwrap()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        // Selection operations accept named exactly-one-vertex anchors too.
        let mut base = p.clone();
        let last = base.steps.pop().unwrap();
        let crate::program::Action::Edit { target, .. } = last.action else {
            unreachable!()
        };
        let mut named = Document::new(PolyMesh::default()).unwrap();
        named
            .apply_commands(
                "base",
                vec![
                    Command::DefineProgram { program: base },
                    Command::BakeProgram {},
                ],
                &mut Reference,
            )
            .unwrap();
        let mut params = direct_params("bevel_quad_chain_terminated");
        params["start_poles"] = json!([{"vertex":"pole_start"}]);
        params["end_poles"] = json!([{"vertex":"pole_end"}]);
        let commands = vec![
            Command::SetSelection {
                name: "chain".into(),
                selection: target.resolve(named.content(), "chain").unwrap(),
            },
            Command::SetSelection {
                name: "pole_start".into(),
                selection: crate::resolve(named.content(), "$stations.vertices.station_0").unwrap(),
            },
            Command::SetSelection {
                name: "pole_end".into(),
                selection: crate::resolve(named.content(), "$stations.vertices.station_1").unwrap(),
            },
            Command::ApplyToSelection {
                name: "chain".into(),
                operation: serde_json::from_value(
                    json!({"kind":"bevel_quad_chain_terminated","params":params}),
                )
                .unwrap(),
                output_prefix: Some("result".into()),
            },
        ];
        named
            .apply_commands("named", commands, &mut Reference)
            .unwrap();
        assert_eq!(
            named
                .resolve_selection("$result.vertices.poles_three")
                .unwrap()
                .len(),
            2
        );
    }
}
