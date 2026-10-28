//! Absolute elevation controls over a bounded profiled terrain-network chain.
use super::*;
use crate::terrain_network::TerrainNetworkParams;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainCorridorParams {
    pub network: TerrainNetworkParams,
    /// Absolute centerline heights, in network node order. Profile heights are offsets.
    pub elevations: Vec<f64>,
}
pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainCorridorParams,
) -> Result<OperationPlan, ModelError> {
    terrain_network::plan_with_elevations(source, faces, &p.network, Some(&p.elevations))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain_network::{TerrainNetworkNode, TerrainSectionKnot};
    #[test]
    fn authored_grade_ignores_terrain_relief_and_changes_width() {
        let terrain = game::plan(
            &PolyMesh::default(),
            &game::GameOperation::Create {
                surface: game::Surface::Heightfield {
                    size: [8., 8.],
                    divisions: [2, 2],
                    heights: vec![0., 0.2, 0., 0.2, 0.4, 0.2, 0., 0.2, 0.],
                    diagonal: game::HeightfieldDiagonal::SouthwestNortheast,
                    base: None,
                },
                origin: [0.; 3],
                material: 7,
            },
        )
        .unwrap();
        let source = terrain.topology;
        let faces = terrain.output_roles["top"].clone();
        let p = TerrainCorridorParams {
            network: TerrainNetworkParams {
                nodes: vec![
                    TerrainNetworkNode {
                        point: [-2., 0.],
                        width: 0.5,
                        turn: None,
                    },
                    TerrainNetworkNode {
                        point: [2., 0.],
                        width: 1.,
                        turn: None,
                    },
                ],
                edges: vec![[0, 1]],
                profile: vec![
                    TerrainSectionKnot {
                        fraction: -1.,
                        height: 0.,
                    },
                    TerrainSectionKnot {
                        fraction: 0.,
                        height: 0.,
                    },
                    TerrainSectionKnot {
                        fraction: 1.,
                        height: 0.,
                    },
                ],
                vertical_offset: 0.,
                thickness: Some(0.125),
                junction: None,
            },
            elevations: vec![1., 2.],
        };
        let out = plan(&source, &faces, &p).unwrap();
        for id in &out.output_roles["top"] {
            for id in &out.topology.faces[id].vertices {
                let q = out.topology.vertices[id];
                assert!((q[2] - (1.5 + 0.25 * q[0])).abs() < 1e-6);
            }
        }
        for (id, q) in &source.vertices {
            assert_eq!(out.topology.vertices[id], *q);
        }
        for (id, f) in &source.faces {
            assert_eq!(out.topology.faces[id], *f);
        }
        let mut bad = p.clone();
        bad.elevations.pop();
        assert!(plan(&source, &faces, &bad).is_err());
    }
}
