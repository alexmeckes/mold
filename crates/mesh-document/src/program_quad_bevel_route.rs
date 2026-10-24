//! Lossless route controls and independently resolved semantic anchors.
use crate::program_connected_bevel::{Pole, Terminated};
use crate::program_controlled_bevel::{Controlled, EndControl, WidthControl};
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ending<T, S> {
    pub length: S,
    pub poles: Vec<Pole<T, S>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S: Default> {
    pub width: WidthControl<T, S>,
    pub profile: Vec<[S; 2]>,
    #[serde(default)]
    pub corner_support: Vec<S>,
    #[serde(default)]
    pub pole_offset: usize,
    #[serde(default)]
    pub corner_bias: S,
    pub start: Option<Ending<T, S>>,
    pub end: Option<Ending<T, S>>,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;
impl<T: Clone, S: Clone + Default> Params<T, S> {
    fn controlled(&self) -> Controlled<T, S> {
        Controlled {
            width: self.width.clone(),
            profile: self.profile.clone(),
            ends: EndControl::Capped,
        }
    }
    fn terminated(&self) -> Terminated<T, S> {
        Terminated {
            width: self.profile[0][0].clone(),
            profile: self.profile.clone(),
            start_length: self
                .start
                .as_ref()
                .map(|e| e.length.clone())
                .unwrap_or_else(|| self.profile[0][0].clone()),
            end_length: self
                .end
                .as_ref()
                .map(|e| e.length.clone())
                .unwrap_or_else(|| self.profile[0][0].clone()),
            start_poles: self
                .start
                .as_ref()
                .map(|e| e.poles.clone())
                .unwrap_or_default(),
            end_poles: self
                .end
                .as_ref()
                .map(|e| e.poles.clone())
                .unwrap_or_default(),
        }
    }
}
impl ProgramParams {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionParams> {
        if !(3..=17).contains(&self.profile.len())
            || self.profile.len().is_multiple_of(2)
            || self.corner_support.len() > 8
        {
            return Err(failure(
                None,
                "quad route requires odd 3..17 profile samples and at most eight support fractions",
            ));
        }
        let controlled = self.controlled().compile(p)?;
        let terminated = self.terminated().compile(p)?;
        Ok(SelectionParams {
            width: controlled.width,
            profile: controlled.profile,
            corner_support: self
                .corner_support
                .iter()
                .map(|v| v.evaluate_f64(p))
                .collect::<Result<_>>()?,
            pole_offset: self.pole_offset,
            corner_bias: self.corner_bias.evaluate_f64(p)?,
            start: self.start.as_ref().map(|_| Ending {
                length: terminated.start_length,
                poles: terminated.start_poles,
            }),
            end: self.end.as_ref().map(|_| Ending {
                length: terminated.end_length,
                poles: terminated.end_poles,
            }),
        })
    }
}
impl SelectionParams {
    pub(crate) fn resolve(&self, c: &Content) -> Result<mesh_model::quad_bevel_route::Params> {
        if !(3..=17).contains(&self.profile.len()) || self.profile.len().is_multiple_of(2) {
            return Err(crate::DocumentError::Invalid(
                "route requires odd 3..17 profile samples".into(),
            ));
        }
        let controlled = self.controlled().resolve(c)?;
        let terminated = self.terminated().resolve(c)?;
        Ok(mesh_model::quad_bevel_route::Params {
            width: controlled.width,
            profile: controlled.profile,
            corner_support: self.corner_support.clone(),
            pole_offset: self.pole_offset,
            corner_bias: self.corner_bias,
            start: self
                .start
                .as_ref()
                .map(|_| mesh_model::quad_bevel_route_controls::Ending {
                    length: terminated.start_length,
                    poles: terminated.start_poles,
                }),
            end: self
                .end
                .as_ref()
                .map(|_| mesh_model::quad_bevel_route_controls::Ending {
                    length: terminated.end_length,
                    poles: terminated.end_poles,
                }),
        })
    }
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::BevelQuadRoute { .. })
        && (target.entity_kind != crate::EntityKind::Edge
            || target.min_count < 2
            || target.max_count > 64)
    {
        return Err(failure(
            None,
            "quad bevel routes require count-checked 2..64 edges",
        ));
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    let mut out = vec![];
    if let Edit::BevelQuadRoute { params } = edit {
        if let WidthControl::Stations { stations, .. } = &params.width {
            for station in stations {
                if let crate::program_controlled_bevel::StationAnchor::Vertex { vertex } =
                    &station.anchor
                {
                    out.push(vertex);
                }
            }
        }
        for ending in params.start.iter().chain(params.end.iter()) {
            for pole in &ending.poles {
                if let Pole::Vertex { vertex } = pole {
                    out.push(vertex);
                }
            }
        }
        for target in &out {
            if target.entity_kind != crate::EntityKind::Vertex
                || target.min_count != 1
                || target.max_count != 1
            {
                return Err(failure(
                    None,
                    "route anchors require exactly-one-vertex targets",
                ));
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
    if let (Edit::BevelQuadRoute { params }, SelectionOperation::BevelQuadRoute { params: out }) =
        (edit, compiled)
    {
        let mut controlled = SelectionOperation::BevelQuadChainControlled {
            params: out.controlled(),
        };
        crate::program_controlled_bevel::bind(
            &Edit::BevelQuadChainControlled {
                params: params.controlled(),
            },
            &mut controlled,
            c,
            step,
        )?;
        if let SelectionOperation::BevelQuadChainControlled { params } = controlled {
            out.width = params.width;
        }
        let mut terminated = SelectionOperation::BevelQuadChainTerminated {
            params: out.terminated(),
        };
        crate::program_connected_bevel::bind(
            &Edit::BevelQuadChainTerminated {
                params: params.terminated(),
            },
            &mut terminated,
            c,
            step,
        )?;
        if let SelectionOperation::BevelQuadChainTerminated { params } = terminated {
            if let Some(e) = &mut out.start {
                e.poles = params.start_poles;
            }
            if let Some(e) = &mut out.end {
                e.poles = params.end_poles;
            }
        }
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
    pub(crate) fn direct_params(_kind: &str) -> Value {
        json!({"width":{"kind":"constant","width":0.15},"profile":[[1,0],[0.5625,0.0625],[0.25,0.25],[0.0625,0.5625],[0,1]],"corner_support":[],"pole_offset":0,"corner_bias":0,"start":{"length":4,"poles":[2]},"end":{"length":4,"poles":[2]}})
    }
    pub(crate) fn variant_program(_kind: &str) -> Program {
        let p =
            crate::program_connected_bevel::tests::variant_program("bevel_quad_chain_terminated");
        let mut v = serde_json::to_value(p).unwrap();
        let mut params = direct_params("");
        params["width"]["width"] = json!({"parameter":"control"});
        v["steps"][1]["action"]["operation"] = json!({"kind":"bevel_quad_route","params":params});
        serde_json::from_value(v).unwrap()
    }
    fn role(_kind: &str) -> &str {
        "$result.bevel"
    }
    #[test]
    fn quad_route_programs_regenerate_preview_replay_native_and_fail_atomically() {
        let kind = "bevel_quad_route";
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
    #[test]
    fn named_selection_operations_resolve_and_roundtrip() {
        let kind = "bevel_quad_route";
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
        let op = serde_json::from_value(json!({"kind":kind,"params":direct_params(kind)})).unwrap();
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
    #[test]
    fn route_controls_preserve_f64_and_require_exact_semantic_anchors() {
        let p = variant_program("");
        let v: f64 = 0.100000000000123;
        let mut params = direct_params("");
        params["width"]["width"] = json!(v);
        params["profile"][1] = json!([v, v]);
        params["corner_bias"] = json!(v);
        params["corner_support"] = json!([v]);
        params["start"]["length"] = json!(v);
        params["start"]["poles"] = json!([v]);
        let control: ProgramParams = serde_json::from_value(params).unwrap();
        let out = control.compile(&p).unwrap();
        assert_eq!(out.corner_bias.to_bits(), v.to_bits());
        assert_eq!(out.corner_support, [v]);
        assert_eq!(out.profile[1], [v, v]);
        assert_eq!(out.width, WidthControl::Constant { width: v });
        assert_eq!(out.start.as_ref().unwrap().poles, vec![Pole::Distance(v)]);
        assert_eq!(out.start.as_ref().unwrap().length.to_bits(), v.to_bits());
        assert_eq!(
            serde_json::from_str::<SelectionParams>(&serde_json::to_string(&out).unwrap()).unwrap(),
            out
        );
        for location in ["pole", "width"] {
            for count in [1, 2] {
                let target = json!({"source":{"kind":"output","step":"grid","role":"vertices"},"entity_kind":"vertex","min_count":1,"max_count":count});
                let mut params = direct_params("");
                if location == "pole" {
                    params["start"]["poles"] = json!([{"vertex":target}]);
                } else {
                    params["width"] = json!({"kind":"stations","interpolation":"linear","stations":[{"anchor":{"kind":"vertex","vertex":target},"width":v}]});
                }
                let edit: Edit =
                    serde_json::from_value(json!({"kind":"bevel_quad_route","params":params}))
                        .unwrap();
                assert_eq!(dependencies(&edit).is_ok(), count == 1);
            }
        }
    }
    #[test]
    fn semantic_route_poles_and_width_stations_regenerate_independently() {
        let mut p = serde_json::to_value(variant_program("")).unwrap();
        let mut result = p["steps"].as_array_mut().unwrap().pop().unwrap();
        let source = result["action"]["target"].clone();
        p["parameters"]["station"] = json!({"value":2.100000000123,"min":2.05,"max":2.2});
        p["steps"].as_array_mut().unwrap().push(json!({"name":"stations","action":{"kind":"edit","target":source,"operation":{"kind":"insert_quad_chain_stations","params":{"distances":[{"parameter":"station"},13.900000000123]}}}}));
        let target = |role: &str| json!({"source":{"kind":"output","step":"stations","role":role},"entity_kind":"vertex","min_count":1,"max_count":1});
        result["action"]["target"] = json!({"source":{"kind":"output","step":"stations","role":"edges.chain"},"entity_kind":"edge","min_count":18,"max_count":18});
        result["action"]["operation"]["params"]["start"]["poles"] =
            json!([{"vertex":target("vertices.station_0")}]);
        result["action"]["operation"]["params"]["end"]["poles"] =
            json!([{"vertex":target("vertices.station_1")}]);
        let endpoint = |y: f64| json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,y,0],"max":[0,y,0]}},"entity_kind":"vertex","min_count":1,"max_count":1});
        result["action"]["operation"]["params"]["width"] = json!({"kind":"stations","interpolation":"linear","stations":[{"anchor":{"kind":"vertex","vertex":endpoint(-8.)},"width":0.15},{"anchor":{"kind":"vertex","vertex":target("vertices.station_0")},"width":0.16},{"anchor":{"kind":"vertex","vertex":endpoint(8.)},"width":0.15}]});
        p["steps"].as_array_mut().unwrap().push(result);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "semantic",
            vec![Command::DefineProgram {
                program: serde_json::from_value(p.clone()).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap();
        let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        for doc in [&mut d, &mut reopened] {
            doc.apply_commands(
                "change-station",
                vec![Command::SetParameters {
                    values: [("station".into(), 2.15)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(d.content(), reopened.content());
        for (i, path) in ["start", "end"].into_iter().enumerate() {
            let mut bad = p.clone();
            bad["steps"][2]["action"]["operation"]["params"][path]["poles"][0]["vertex"]["source"]
                ["step"] = json!("future");
            let before = d.content().clone();
            assert!(
                d.apply_commands(
                    format!("future-{i}"),
                    vec![Command::ReplaceProgram {
                        program: serde_json::from_value(bad).unwrap()
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &before);
        }
    }
    #[test]
    fn malformed_route_profiles_and_support_counts_reject_before_indexing() {
        let p = variant_program("");
        for profile in [
            json!([]),
            json!([[1, 0], [0, 1]]),
            json!(vec![[1., 0.]; 19]),
        ] {
            let mut params = direct_params("");
            params["profile"] = profile;
            let program: ProgramParams = serde_json::from_value(params.clone()).unwrap();
            assert!(program.compile(&p).is_err());
            let selection: SelectionParams = serde_json::from_value(params).unwrap();
            let d = Document::new(PolyMesh::default()).unwrap();
            assert!(selection.resolve(d.content()).is_err());
        }
        let mut params = direct_params("");
        params["corner_support"] = json!(vec![0.1; 9]);
        let program: ProgramParams = serde_json::from_value(params).unwrap();
        assert!(program.compile(&p).is_err());
    }
}
