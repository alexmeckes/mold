//! Checks consumers against explicit ring topology, independently of the workflow.
use mesh_model::{
    queries::{Query, evaluate},
    *,
};
fn apply(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn annulus() -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0., 0.],
                    size: [6., 4.],
                },
                holes: vec![ProfileHole {
                    name: "slot".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [2., 1.],
                    },
                }],
            },
        }),
    )
}
#[test]
fn queries_and_bevel_follow_boundaries_and_preserve_hole_attributes() {
    let mut source = annulus();
    let face = *source.faces.keys().next().unwrap();
    let boundary = evaluate(&source, &Query::BoundaryLoops {}).unwrap();
    assert_eq!(boundary.boundary_loops.len(), 2);
    assert_eq!(boundary.edges.len(), 8);
    assert_eq!(
        evaluate(
            &source,
            &Query::ConnectedFaces {
                seeds: vec![face],
                material_barrier: false
            }
        )
        .unwrap()
        .faces,
        vec![face]
    );
    let hole = source.faces[&face].rings().unwrap()[1].to_vec();
    let tagged = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&hole[0]) && e.vertices.contains(&hole[1]))
        .unwrap()
        .0;
    source.edges.get_mut(&tagged).unwrap().seam = true;
    source.edges.get_mut(&tagged).unwrap().crease = 0.75;
    source.faces.get_mut(&face).unwrap().material = 9;
    let extrusion = plan(&source, &Operation::ExtrudeProfile { face, height: 1. }).unwrap();
    let solid = evaluate_reference(&extrusion).unwrap();
    assert_eq!(
        solid
            .edges
            .values()
            .filter(|e| e.seam && e.crease == 0.75)
            .count(),
        2
    );
    assert_eq!(extrusion.output_roles["hole_walls.slot"].len(), 4);
    assert!(
        evaluate(&solid, &Query::BoundaryLoops {})
            .unwrap()
            .boundary_loops
            .is_empty()
    );
    assert_eq!(
        evaluate(
            &solid,
            &Query::SharpEdges {
                minimum_angle_degrees: 80.,
                include_boundary: false
            }
        )
        .unwrap()
        .edges
        .len(),
        solid.edges.len()
    );
    let bottom = extrusion.output_roles["bottom"][0];
    let before = solid.faces[&bottom].clone();
    let bevel = plan(
        &solid,
        &Operation::BevelEdges {
            edges: extrusion.edge_roles["bottom_outer"].clone(),
            width: 0.1,
        },
    )
    .unwrap();
    let final_mesh = evaluate_reference(&bevel).unwrap();
    let after = &final_mesh.faces[&bottom];
    assert_eq!(after.hole_names, vec!["slot"]);
    assert_eq!(after.material, 9);
    let old_hole = before.ring_ranges().unwrap()[1].clone();
    let new_hole = after.ring_ranges().unwrap()[1].clone();
    assert_eq!(
        before.vertices[old_hole.clone()],
        after.vertices[new_hole.clone()]
    );
    assert_eq!(before.corner_uvs[old_hole], after.corner_uvs[new_hole]);
    assert_eq!(
        final_mesh
            .edges
            .values()
            .filter(|e| e.seam && e.crease == 0.75)
            .count(),
        2
    );
    let index = spatial::SpatialIndex::new(&final_mesh).unwrap();
    assert!(
        index
            .ray_cast([0., 0., 2.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
    assert!(
        index
            .ray_cast([2., 0., 2.], [0., 0., -1.])
            .unwrap()
            .is_some()
    );
}
#[test]
fn rotated_profile_extrudes_along_normal_and_query_void_stays_open() {
    let source = annulus();
    let ids = source.vertices.keys().copied().collect();
    let turned = apply(
        &source,
        Operation::Transform {
            vertices: ids,
            matrix: [[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]],
            offset: [10., 2., -3.],
        },
    );
    let face = *turned.faces.keys().next().unwrap();
    assert_eq!(
        select_normal(&turned, [0., -1., 0.], 0.99).unwrap(),
        vec![face]
    );
    let solid = apply(&turned, Operation::ExtrudeProfile { face, height: 1.5 });
    let index = spatial::SpatialIndex::new(&solid).unwrap();
    assert!(
        index
            .ray_cast([10., -2., -3.], [0., 1., 0.])
            .unwrap()
            .is_none()
    );
    let hit = index
        .ray_cast([12., -2., -3.], [0., 1., 0.])
        .unwrap()
        .unwrap();
    assert!((hit.point[1] - 0.5).abs() < 1e-6);
}
