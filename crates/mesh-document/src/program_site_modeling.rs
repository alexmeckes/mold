//! Site construction controls preserve authored f64 through Scalar regeneration.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};
fn pair(v: &[Scalar; 2], p: &Program) -> Result<[f64; 2]> {
    Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?])
}
fn triple(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}
fn polygon(v: &[[Scalar; 2]], p: &Program) -> Result<Vec<[f64; 2]>> {
    v.iter().map(|v| pair(v, p)).collect()
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainGrade {
    pub footprint: Vec<[Scalar; 2]>,
    pub transition: Vec<[Scalar; 2]>,
    pub plane: [Scalar; 3],
    pub max_displacement: Scalar,
}
impl TerrainGrade {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::terrain_grade::TerrainGradeParams> {
        Ok(mesh_model::terrain_grade::TerrainGradeParams {
            footprint: polygon(&self.footprint, p)?,
            transition: polygon(&self.transition, p)?,
            plane: triple(&self.plane, p)?,
            max_displacement: self.max_displacement.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainFootprint {
    pub footprint: Vec<[Scalar; 2]>,
    pub top_plane: [Scalar; 3],
    pub vertical_offset: Scalar,
    pub material: u32,
}
impl TerrainFootprint {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::terrain_footprint::TerrainFootprintParams> {
        Ok(mesh_model::terrain_footprint::TerrainFootprintParams {
            footprint: polygon(&self.footprint, p)?,
            top_plane: triple(&self.top_plane, p)?,
            vertical_offset: self.vertical_offset.evaluate_f64(p)?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainRoundedTurn {
    pub radius: Scalar,
    pub segments: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetworkNode {
    pub point: [Scalar; 2],
    pub width: Scalar,
    pub turn: Option<TerrainRoundedTurn>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainSectionKnot {
    pub fraction: Scalar,
    pub height: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetworkJunction {
    pub radius: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetwork {
    pub nodes: Vec<TerrainNetworkNode>,
    pub edges: Vec<[usize; 2]>,
    pub profile: Vec<TerrainSectionKnot>,
    pub vertical_offset: Scalar,
    pub thickness: Option<Scalar>,
    pub junction: Option<TerrainNetworkJunction>,
}
impl TerrainNetwork {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::terrain_network::TerrainNetworkParams> {
        use mesh_model::terrain_network as n;
        Ok(n::TerrainNetworkParams {
            nodes: self
                .nodes
                .iter()
                .map(|v| {
                    Ok(n::TerrainNetworkNode {
                        point: pair(&v.point, p)?,
                        width: v.width.evaluate_f64(p)?,
                        turn: v
                            .turn
                            .as_ref()
                            .map(|t| {
                                Ok::<_, crate::DocumentError>(n::TerrainRoundedTurn {
                                    radius: t.radius.evaluate_f64(p)?,
                                    segments: t.segments,
                                })
                            })
                            .transpose()?,
                    })
                })
                .collect::<Result<_>>()?,
            edges: self.edges.clone(),
            profile: self
                .profile
                .iter()
                .map(|k| {
                    Ok(n::TerrainSectionKnot {
                        fraction: k.fraction.evaluate_f64(p)?,
                        height: k.height.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            vertical_offset: self.vertical_offset.evaluate_f64(p)?,
            thickness: self
                .thickness
                .as_ref()
                .map(|v| v.evaluate_f64(p))
                .transpose()?,
            junction: self
                .junction
                .as_ref()
                .map(|j| {
                    Ok::<_, crate::DocumentError>(n::TerrainNetworkJunction {
                        radius: j.radius.evaluate_f64(p)?,
                    })
                })
                .transpose()?,
        })
    }
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(
        edit,
        Edit::TerrainGrade { .. }
            | Edit::TerrainFootprint { .. }
            | Edit::TerrainNetwork { .. }
            | Edit::TerrainCorridor { .. }
            | Edit::TerrainEarthwork { .. }
            | Edit::RetainingWall { .. }
    ) && (target.entity_kind != EntityKind::Face
        || target.min_count < 1
        || target.max_count > 2048)
    {
        return Err(failure(
            None,
            "site operations require count-checked 1..2048 terrain face targets",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};
    pub(crate) fn params(kind: &str) -> Value {
        crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone()
    }
    pub(crate) fn program(kind: &str) -> Program {
        if kind == "stairs" {
            return serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"site","action":{"kind":"stairs","params":params(kind)}}]})).unwrap();
        }
        serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
            {"name":"terrain","action":{"kind":"game_surface","surface":{"kind":"heightfield","size":[8,8],"divisions":[2,2],"heights":[0,0,0,0,0,0,0,0,0],"diagonal":"southwest_northeast","base":null},"origin":[0,0,0],"material":2}},
            {"name":"site","action":{"kind":"edit","target":{"source":{"kind":"output","step":"terrain","role":"top"},"entity_kind":"face","min_count":8,"max_count":8},"operation":{"kind":kind,"params":params(kind)}}}
        ]})).unwrap()
    }
    #[test]
    fn site_scalar_controls_preserve_f64_through_all_wrappers() {
        let p = program("terrain_grade");
        let precise = 0.100000000000123_f64;
        let mut value = params("terrain_grade");
        value["plane"][0] = json!(precise);
        value["max_displacement"] = json!(precise);
        let typed: TerrainGrade = serde_json::from_value(value.clone()).unwrap();
        let expected: mesh_model::terrain_grade::TerrainGradeParams =
            serde_json::from_value(value).unwrap();
        assert_eq!(typed.compile(&p).unwrap(), expected);
        let mut value = params("terrain_footprint");
        value["top_plane"][0] = json!(precise);
        value["vertical_offset"] = json!(precise);
        let typed: TerrainFootprint = serde_json::from_value(value.clone()).unwrap();
        let expected: mesh_model::terrain_footprint::TerrainFootprintParams =
            serde_json::from_value(value).unwrap();
        assert_eq!(typed.compile(&p).unwrap(), expected);
        let mut value = params("terrain_network");
        value["nodes"][0]["point"][0] = json!(precise);
        value["nodes"][0]["width"] = json!(precise);
        value["nodes"][0]["turn"] = json!({"radius":precise,"segments":4});
        value["profile"][0]["height"] = json!(precise);
        value["vertical_offset"] = json!(precise);
        value["thickness"] = json!(precise);
        value["junction"] = json!({"radius":precise});
        let typed: TerrainNetwork = serde_json::from_value(value.clone()).unwrap();
        let expected: mesh_model::terrain_network::TerrainNetworkParams =
            serde_json::from_value(value).unwrap();
        assert_eq!(typed.compile(&p).unwrap(), expected);
    }
    #[test]
    fn site_program_targets_are_bounded_face_selections() {
        for kind in [
            "terrain_grade",
            "terrain_footprint",
            "terrain_network",
            "terrain_corridor",
            "terrain_earthwork",
            "retaining_wall",
        ] {
            let mut p = program(kind);
            p.validate().unwrap();
            let crate::program::Action::Edit { target, .. } = &mut p.steps[1].action else {
                panic!()
            };
            target.max_count = 2049;
            assert!(p.validate().is_err());
        }
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::{Command, Document};
    struct Reference;
    impl crate::Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(
            &mut self,
            p: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    #[test]
    fn site_program_preview_replay_regeneration_native_and_atomic_rejection() {
        for kind in ["terrain_grade", "terrain_footprint", "terrain_network"] {
            let mut p = tests::program(kind);
            let value = if kind == "terrain_grade" {
                0.1
            } else if kind == "terrain_footprint" {
                1.
            } else {
                0.25
            };
            p.parameters.insert(
                "control".into(),
                crate::program::Parameter {
                    value,
                    min: value * 0.5,
                    max: value * 2.,
                },
            );
            let scalar = Scalar::Parameter(crate::program::ParameterRef {
                parameter: "control".into(),
                scale: 1.,
                offset: 0.,
            });
            let crate::program::Action::Edit { operation, .. } = &mut p.steps[1].action else {
                panic!()
            };
            match operation {
                Edit::TerrainGrade { params } => params.plane[0] = scalar,
                Edit::TerrainFootprint { params } => params.top_plane[0] = scalar,
                Edit::TerrainNetwork { params } => params.nodes[0].width = scalar,
                _ => panic!(),
            }
            let mut doc = Document::new(mesh_model::PolyMesh::default()).unwrap();
            let before = doc.content().clone();
            let command = Command::DefineProgram { program: p };
            let private = doc
                .prepare_commands(kind, vec![command.clone()], &mut Reference)
                .unwrap();
            assert_eq!(doc.content(), &before);
            doc.commit(private).unwrap();
            assert!(
                doc.apply_commands(kind, vec![command], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let initial = doc.content().clone();
            let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
            for d in [&mut doc, &mut reopened] {
                d.apply_commands(
                    "changed",
                    vec![Command::SetParameters {
                        values: [("control".into(), value * 1.25)].into(),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            assert_eq!(doc.content(), reopened.content());
            assert_ne!(doc.content().mesh, initial.mesh);
            let before = doc.content().clone();
            assert!(
                doc.apply_commands(
                    "invalid",
                    vec![Command::SetParameters {
                        values: [("control".into(), value * 3.)].into()
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(doc.content(), &before);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainCorridor {
    pub network: TerrainNetwork,
    pub elevations: Vec<Scalar>,
}
impl TerrainCorridor {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::terrain_corridor::TerrainCorridorParams> {
        Ok(mesh_model::terrain_corridor::TerrainCorridorParams {
            network: self.network.compile(p)?,
            elevations: self
                .elevations
                .iter()
                .map(|v| v.evaluate_f64(p))
                .collect::<Result<_>>()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainEarthwork {
    pub footprint: Vec<[Scalar; 2]>,
    pub transition: Vec<[Scalar; 2]>,
    pub target_triangles: Vec<[[Scalar; 3]; 3]>,
    pub max_displacement: Scalar,
}
impl TerrainEarthwork {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::terrain_earthwork::TerrainEarthworkParams> {
        Ok(mesh_model::terrain_earthwork::TerrainEarthworkParams {
            footprint: polygon(&self.footprint, p)?,
            transition: polygon(&self.transition, p)?,
            target_triangles: self
                .target_triangles
                .iter()
                .map(|t| Ok([triple(&t[0], p)?, triple(&t[1], p)?, triple(&t[2], p)?]))
                .collect::<Result<_>>()?,
            max_displacement: self.max_displacement.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RetainingWall {
    pub path: Vec<[Scalar; 2]>,
    pub thickness: Scalar,
    pub top_elevations: Vec<Scalar>,
    pub top_mode: mesh_model::retaining_wall::RetainingWallTopMode,
    pub vertical_offset: Scalar,
    pub material: u32,
}
impl RetainingWall {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::retaining_wall::RetainingWallParams> {
        Ok(mesh_model::retaining_wall::RetainingWallParams {
            path: polygon(&self.path, p)?,
            thickness: self.thickness.evaluate_f64(p)?,
            top_elevations: self
                .top_elevations
                .iter()
                .map(|v| v.evaluate_f64(p))
                .collect::<Result<_>>()?,
            top_mode: self.top_mode,
            vertical_offset: self.vertical_offset.evaluate_f64(p)?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stairs {
    pub origin: [Scalar; 2],
    pub direction: [Scalar; 2],
    pub start_elevation: Scalar,
    pub end_elevation: Scalar,
    pub width: Scalar,
    pub riser_count: u32,
    pub tread_depth: Scalar,
    pub bottom_elevation: Scalar,
    pub start_landing: Scalar,
    pub end_landing: Scalar,
    pub material: u32,
}
impl Stairs {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::stairs::StairsParams> {
        Ok(mesh_model::stairs::StairsParams {
            origin: pair(&self.origin, p)?,
            direction: pair(&self.direction, p)?,
            start_elevation: self.start_elevation.evaluate_f64(p)?,
            end_elevation: self.end_elevation.evaluate_f64(p)?,
            width: self.width.evaluate_f64(p)?,
            riser_count: self.riser_count,
            tread_depth: self.tread_depth.evaluate_f64(p)?,
            bottom_elevation: self.bottom_elevation.evaluate_f64(p)?,
            start_landing: self.start_landing.evaluate_f64(p)?,
            end_landing: self.end_landing.evaluate_f64(p)?,
            material: self.material,
        })
    }
}

#[cfg(test)]
mod access_runtime_tests {
    use super::*;
    use crate::{Command, Document};
    struct Reference;
    impl crate::Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(
            &mut self,
            p: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    #[test]
    fn site_access_scalar_wrappers_preserve_authored_f64() {
        let p = tests::program("stairs");
        let precise = 0.100000000000123_f64;
        let mut v = tests::params("terrain_corridor");
        v["elevations"][0] = serde_json::json!(precise);
        assert_eq!(
            serde_json::from_value::<TerrainCorridor>(v.clone())
                .unwrap()
                .compile(&p)
                .unwrap(),
            serde_json::from_value(v).unwrap()
        );
        let mut v = tests::params("terrain_earthwork");
        v["target_triangles"][0][0][2] = serde_json::json!(precise);
        assert_eq!(
            serde_json::from_value::<TerrainEarthwork>(v.clone())
                .unwrap()
                .compile(&p)
                .unwrap(),
            serde_json::from_value(v).unwrap()
        );
        let mut v = tests::params("retaining_wall");
        v["top_elevations"][0] = serde_json::json!(precise);
        assert_eq!(
            serde_json::from_value::<RetainingWall>(v.clone())
                .unwrap()
                .compile(&p)
                .unwrap(),
            serde_json::from_value(v).unwrap()
        );
        let mut v = tests::params("stairs");
        v["start_elevation"] = serde_json::json!(precise);
        assert_eq!(
            serde_json::from_value::<Stairs>(v.clone())
                .unwrap()
                .compile(&p)
                .unwrap(),
            serde_json::from_value(v).unwrap()
        );
    }
    #[test]
    fn site_access_preview_replay_undo_redo_native_current_regeneration_atomicity() {
        for kind in [
            "terrain_corridor",
            "terrain_earthwork",
            "retaining_wall",
            "stairs",
        ] {
            let mut p = tests::program(kind);
            p.parameters.insert(
                "control".into(),
                crate::program::Parameter {
                    value: 1.,
                    min: 0.5,
                    max: 2.,
                },
            );
            let scalar = Scalar::Parameter(crate::program::ParameterRef {
                parameter: "control".into(),
                scale: 1.,
                offset: 0.,
            });
            match &mut p.steps.last_mut().unwrap().action {
                crate::program::Action::Stairs { params } => params.width = scalar,
                crate::program::Action::Edit { operation, .. } => match operation {
                    Edit::TerrainCorridor { params } => params.elevations[0] = scalar,
                    Edit::TerrainEarthwork { params } => {
                        params.max_displacement = Scalar::Literal(2.);
                        for t in &mut params.target_triangles {
                            for v in t {
                                v[2] = scalar.clone();
                            }
                        }
                    }
                    Edit::RetainingWall { params } => params.top_elevations[0] = scalar,
                    _ => panic!(),
                },
                _ => panic!(),
            }
            let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
            let before = d.content().clone();
            let c = Command::DefineProgram { program: p };
            let preview = d
                .prepare_commands(kind, vec![c.clone()], &mut Reference)
                .unwrap();
            assert_eq!(d.content(), &before);
            d.commit(preview).unwrap();
            assert!(
                d.apply_commands(kind, vec![c], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let built = d.content().clone();
            let mut invalid = tests::params(kind);
            match kind {
                "stairs" => invalid["width"] = serde_json::json!(0),
                "retaining_wall" => invalid["thickness"] = serde_json::json!(0),
                "terrain_corridor" => invalid["elevations"] = serde_json::json!([]),
                _ => invalid["max_displacement"] = serde_json::json!(0),
            }
            let mut bad_program = tests::program(kind);
            match &mut bad_program.steps.last_mut().unwrap().action {
                crate::program::Action::Stairs { params } => {
                    *params = serde_json::from_value(invalid).unwrap()
                }
                crate::program::Action::Edit { operation, .. } => {
                    *operation =
                        serde_json::from_value(serde_json::json!({"kind":kind,"params":invalid}))
                            .unwrap()
                }
                _ => panic!(),
            }
            assert!(
                d.apply_commands(
                    "bad_geometry",
                    vec![Command::ReplaceProgram {
                        program: bad_program
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &built);

            d.undo().unwrap();
            assert_eq!(d.content(), &before);
            d.redo().unwrap();
            assert_eq!(d.content(), &built);
            let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
            let mut current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
            for doc in [&mut d, &mut reopened, &mut current] {
                doc.apply_commands(
                    "change",
                    vec![Command::SetParameters {
                        values: [("control".into(), 1.25)].into(),
                    }],
                    &mut Reference,
                )
                .unwrap();
                assert_ne!(doc.content().mesh, built.mesh);
                let before = doc.content().clone();
                assert!(
                    doc.apply_commands(
                        "invalid",
                        vec![Command::SetParameters {
                            values: [("control".into(), 3.)].into()
                        }],
                        &mut Reference
                    )
                    .is_err()
                );
                assert_eq!(doc.content(), &before);
            }
            assert_eq!(d.content(), reopened.content());
            assert_eq!(d.content(), current.content());
        }
    }
}
