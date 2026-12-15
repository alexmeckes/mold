use mesh_document::{
    guards::{self, Goal},
    program::Target,
    *,
};
use mesh_model::*;
use serde_json::json;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn fixture() -> (Document, Reference) {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    let command = serde_json::from_value(json!({"command":"operation","output_prefix":"profile","operation":{"kind":"primitive","parameters":{"kind":"profile","profile":{"outer":{"kind":"rectangle","center":[0,0],"size":[8,6]},"holes":[{"name":"left","shape":{"kind":"rectangle","center":[-2,0],"size":[1,1]}},{"name":"right","shape":{"kind":"rectangle","center":[2,0],"size":[1,1]}}]}}}})).unwrap();
    document
        .apply_commands("profile", vec![command], &mut executor)
        .unwrap();
    (document, executor)
}
fn target() -> Target {
    serde_json::from_value(json!({"source":{"kind":"output","step":"profile","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1})).unwrap()
}
fn goal() -> Goal {
    Goal::PreserveFaceBoundary { target: target() }
}
fn face(content: &Content) -> FaceId {
    *content.mesh.faces.keys().next().unwrap()
}
fn passed(before: &Content, after: &Content) -> bool {
    guards::evaluate(before, after, &[goal()]).unwrap().passed
}

#[test]
fn boundary_guard_re_resolves_ids_and_matches_oriented_named_rings() {
    let (document, _) = fixture();
    let before = document.content();
    let mut after = before.clone();
    let old_face = face(&after);
    let new_face = FaceId(old_face.0 + 10000);
    let mut polygon = after.mesh.faces.remove(&old_face).unwrap();
    after.mesh.vertices = after
        .mesh
        .vertices
        .iter()
        .map(|(id, p)| (VertexId(id.0 + 10000), *p))
        .collect();
    for edge in after.mesh.edges.values_mut() {
        for vertex in &mut edge.vertices {
            vertex.0 += 10000;
        }
    }
    for vertex in &mut polygon.vertices {
        vertex.0 += 10000;
    }
    for range in polygon.ring_ranges().unwrap() {
        polygon.vertices[range].rotate_left(1);
    }
    // Named holes may be stored in another order, preserving their oriented boundary.
    let left = polygon.vertices[4..8].to_vec();
    let right = polygon.vertices[8..12].to_vec();
    polygon.vertices[4..8].copy_from_slice(&right);
    polygon.vertices[8..12].copy_from_slice(&left);
    polygon.hole_names.swap(0, 1);
    after.mesh.faces.insert(new_face, polygon);
    after.mesh.next_id += 10000;
    for selection in after.outputs.values_mut() {
        for entity in &mut selection.entities {
            match entity {
                EntityRef::Vertex(id) => id.0 += 10000,
                EntityRef::Face(id) => *id = new_face,
                _ => {}
            }
        }
    }
    mesh_model::validate(&after.mesh).unwrap();
    let report = guards::evaluate(before, &after, &[goal()]).unwrap();
    assert!(report.passed);
    assert_eq!(report.results[0].measured, [3., 3., 12., 12., 3.]);
    assert_ne!(
        before.mesh.faces.keys().next(),
        after.mesh.faces.keys().next()
    );
    assert!(
        before
            .mesh
            .vertices
            .keys()
            .all(|id| !after.mesh.vertices.contains_key(id))
    );

    let mut reversed = after.clone();
    reversed.mesh.faces.get_mut(&new_face).unwrap().vertices[4..8].reverse();
    assert!(!passed(before, &reversed));
    let mut renamed = after.clone();
    renamed.mesh.faces.get_mut(&new_face).unwrap().hole_names[0] = "renamed".into();
    assert!(!passed(before, &renamed));
    let mut absent = after.clone();
    let polygon = absent.mesh.faces.get_mut(&new_face).unwrap();
    polygon.vertices.truncate(8);
    polygon.corner_uvs.truncate(8);
    polygon.hole_names.truncate(1);
    polygon.hole_starts.truncate(1);
    assert!(!passed(before, &absent));
}

#[test]
fn boundary_guard_rejects_hidden_corner_motion_reordering_and_bad_targets() {
    let (document, _) = fixture();
    let before = document.content();
    let id = face(before);
    let mut moved = before.clone();
    let vertex = moved.mesh.faces[&id].vertices[4];
    moved.mesh.vertices.get_mut(&vertex).unwrap()[0] += 0.125;
    // Outer bounds, corner count, hole names and face normal alone cannot detect this.
    assert_eq!(before.mesh.faces[&id], moved.mesh.faces[&id]);
    assert!(!passed(before, &moved));
    let mut reordered = before.clone();
    reordered
        .mesh
        .faces
        .get_mut(&id)
        .unwrap()
        .vertices
        .swap(0, 1);
    assert!(!passed(before, &reordered));
    let mut repeated = before.clone();
    let duplicate = repeated.mesh.faces[&id].vertices[0];
    repeated.mesh.faces.get_mut(&id).unwrap().vertices[1] = duplicate;
    let mut repeated_rotated = repeated.clone();
    repeated_rotated.mesh.faces.get_mut(&id).unwrap().vertices[..4].rotate_left(1);
    assert!(passed(&repeated, &repeated_rotated));
    repeated_rotated
        .mesh
        .faces
        .get_mut(&id)
        .unwrap()
        .vertices
        .swap(0, 1);
    assert!(!passed(&repeated, &repeated_rotated));
    for (kind, min, max) in [
        (EntityKind::Face, 0, 1),
        (EntityKind::Face, 1, 2),
        (EntityKind::Vertex, 1, 1),
    ] {
        let mut target = target();
        target.entity_kind = kind;
        target.min_count = min;
        target.max_count = max;
        assert!(
            guards::evaluate(before, before, &[Goal::PreserveFaceBoundary { target }]).is_err()
        );
    }
    let mut missing = before.clone();
    missing.outputs.remove("profile.faces");
    assert!(guards::evaluate(before, &missing, &[goal()]).is_err());
}

#[test]
fn boundary_guard_transaction_reports_replay_and_native_roundtrip() {
    let (mut document, mut executor) = fixture();
    let commands = vec![Command::CheckGoals {
        goals: vec![goal()],
    }];
    let before = document.content().clone();
    let prepared = document
        .prepare_commands("protected", commands.clone(), &mut executor)
        .unwrap();
    assert!(prepared.goals().unwrap().passed);
    assert_eq!(document.content(), &before);
    let receipt = document.commit(prepared).unwrap();
    let calls = executor.calls;
    let replay = document
        .apply_commands("protected", commands.clone(), &mut executor)
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.goals, receipt.goals);
    assert_eq!(executor.calls, calls);
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert_eq!(reopened.history(), document.history());
    let replay = reopened
        .apply_commands("protected", commands, &mut executor)
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.goals, receipt.goals);
    assert_eq!(executor.calls, calls);
}

fn attribute_goal() -> Goal {
    Goal::PreserveFaceAttributes { target: target() }
}
fn finished_content() -> Content {
    let (document, _) = fixture();
    let mut content = document.content().clone();
    let id = face(&content);
    let polygon = content.mesh.faces.get_mut(&id).unwrap();
    polygon.material = 7;
    polygon.shading = FaceShading::Smooth;
    polygon.corner_uvs = (0..12).map(|i| [i as f32 / 16., i as f32 / 32.]).collect();
    content.mesh.game_attributes.uv1.insert(
        id,
        (0..12)
            .map(|i| [i as f32 / 32., 1. - i as f32 / 32.])
            .collect(),
    );
    content.mesh.game_attributes.colors.insert(
        id,
        (0..12).map(|i| [i as f32 / 16., 0.25, 0.5, 0.75]).collect(),
    );
    content
}
fn attributes_pass(before: &Content, after: &Content) -> bool {
    guards::evaluate(before, after, &[attribute_goal()])
        .unwrap()
        .passed
}
fn permute_corners(content: &Content, order: &[usize]) -> Content {
    let mut candidate = content.clone();
    let id = face(content);
    let source = &content.mesh.faces[&id];
    let polygon = candidate.mesh.faces.get_mut(&id).unwrap();
    polygon.vertices = order.iter().map(|&i| source.vertices[i]).collect();
    polygon.corner_uvs = order.iter().map(|&i| source.corner_uvs[i]).collect();
    candidate.mesh.game_attributes.uv1.insert(
        id,
        order
            .iter()
            .map(|&i| content.mesh.game_attributes.uv1[&id][i])
            .collect(),
    );
    candidate.mesh.game_attributes.colors.insert(
        id,
        order
            .iter()
            .map(|&i| content.mesh.game_attributes.colors[&id][i])
            .collect(),
    );
    candidate
}

#[test]
fn face_attributes_follow_one_corner_alignment_across_cyclic_starts_and_named_holes() {
    let before = finished_content();
    let mut after = permute_corners(&before, &[1, 2, 3, 0, 9, 10, 11, 8, 5, 6, 7, 4]);
    let old = face(&after);
    after
        .mesh
        .faces
        .get_mut(&old)
        .unwrap()
        .hole_names
        .swap(0, 1);
    // Regenerate face and vertex identities, including optional attribute map keys.
    let new = FaceId(old.0 + 10000);
    let mut polygon = after.mesh.faces.remove(&old).unwrap();
    for id in &mut polygon.vertices {
        id.0 += 10000;
    }
    after.mesh.faces.insert(new, polygon);
    after.mesh.vertices = after
        .mesh
        .vertices
        .iter()
        .map(|(id, p)| (VertexId(id.0 + 10000), *p))
        .collect();
    for edge in after.mesh.edges.values_mut() {
        for vertex in &mut edge.vertices {
            vertex.0 += 10000;
        }
    }
    after.mesh.next_id += 10000;
    let uv1 = after.mesh.game_attributes.uv1.remove(&old).unwrap();
    let colors = after.mesh.game_attributes.colors.remove(&old).unwrap();
    after.mesh.game_attributes.uv1.insert(new, uv1);
    after.mesh.game_attributes.colors.insert(new, colors);
    for selection in after.outputs.values_mut() {
        for entity in &mut selection.entities {
            match entity {
                EntityRef::Face(id) => *id = new,
                EntityRef::Vertex(id) => id.0 += 10000,
                _ => {}
            }
        }
    }
    mesh_model::validate(&after.mesh).unwrap();
    let report = guards::evaluate(&before, &after, &[attribute_goal()]).unwrap();
    assert!(report.passed);
    assert_eq!(
        report.results[0].measured,
        [3., 3., 12., 12., 3., 1., 1., 1., 1.]
    );
    let mut misaligned = after.clone();
    misaligned.mesh.game_attributes.uv1.get_mut(&new).unwrap()[..4].rotate_left(1);
    assert!(passed(&before, &misaligned));
    assert!(!attributes_pass(&before, &misaligned));
    let mut wrong_hole = after.clone();
    wrong_hole
        .mesh
        .faces
        .get_mut(&new)
        .unwrap()
        .hole_names
        .swap(0, 1);
    assert!(!attributes_pass(&before, &wrong_hole));
}

#[test]
fn face_attributes_reject_finish_changes_and_optional_channel_removal() {
    let before = finished_content();
    let id = face(&before);
    let mut variants = vec![];
    let mut material = before.clone();
    material.mesh.faces.get_mut(&id).unwrap().material += 1;
    variants.push(material);
    let mut shading = before.clone();
    shading.mesh.faces.get_mut(&id).unwrap().shading = FaceShading::Flat;
    variants.push(shading);
    let mut uv0 = before.clone();
    uv0.mesh.faces.get_mut(&id).unwrap().corner_uvs[3][0] += 0.125;
    variants.push(uv0);
    let mut uv1 = before.clone();
    uv1.mesh.game_attributes.uv1.get_mut(&id).unwrap()[3][0] += 0.125;
    variants.push(uv1);
    let mut colors = before.clone();
    colors.mesh.game_attributes.colors.get_mut(&id).unwrap()[3][0] += 0.125;
    variants.push(colors);
    let mut no_uv1 = before.clone();
    no_uv1.mesh.game_attributes.uv1.remove(&id);
    variants.push(no_uv1.clone());
    let mut no_colors = before.clone();
    no_colors.mesh.game_attributes.colors.remove(&id);
    variants.push(no_colors.clone());
    for changed in variants {
        assert!(passed(&before, &changed));
        assert!(!attributes_pass(&before, &changed));
    }
    assert!(attributes_pass(&no_uv1, &no_uv1));
    assert!(attributes_pass(&no_colors, &no_colors));
    assert!(!attributes_pass(&no_uv1, &before));
    assert!(!attributes_pass(&no_colors, &before));
}

#[test]
fn face_attributes_scan_repeated_positions_and_preserve_signed_zero_channel_bits() {
    let before = finished_content();
    let id = face(&before);
    let mut repeated = before.clone();
    let vertices = repeated.mesh.faces[&id].vertices.clone();
    repeated.mesh.faces.get_mut(&id).unwrap().vertices[..4].copy_from_slice(&[
        vertices[0],
        vertices[1],
        vertices[0],
        vertices[1],
    ]);
    let aligned = permute_corners(&repeated, &[2, 3, 0, 1, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert!(attributes_pass(&repeated, &aligned));
    let mut different = aligned.clone();
    different.mesh.faces.get_mut(&id).unwrap().corner_uvs[0] =
        repeated.mesh.faces[&id].corner_uvs[0];
    assert!(passed(&repeated, &different));
    assert!(!attributes_pass(&repeated, &different));

    let mut negative_position_zero = before.clone();
    let vertex = negative_position_zero.mesh.faces[&id].vertices[0];
    negative_position_zero
        .mesh
        .vertices
        .get_mut(&vertex)
        .unwrap()[2] = -0.0;
    assert!(attributes_pass(&before, &negative_position_zero));
    for channel in 0..3 {
        let mut changed = before.clone();
        match channel {
            0 => changed.mesh.faces.get_mut(&id).unwrap().corner_uvs[0][0] = -0.0,
            1 => changed.mesh.game_attributes.uv1.get_mut(&id).unwrap()[0][0] = -0.0,
            _ => changed.mesh.game_attributes.colors.get_mut(&id).unwrap()[0][0] = -0.0,
        }
        assert!(passed(&before, &changed));
        assert!(!attributes_pass(&before, &changed));
    }
}
