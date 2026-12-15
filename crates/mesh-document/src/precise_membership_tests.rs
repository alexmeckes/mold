use super::*;
fn content() -> PreciseContentV1 {
    let mesh = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut mesh = PreciseMeshV1::from(&mesh);
    // Exercise exact u64 IDs beyond JS's integer range, in every domain.
    let high = (1u64 << 63) + 33;
    let vertices = mesh
        .vertices
        .keys()
        .enumerate()
        .map(|(i, &v)| (v, VertexId(high + i as u64)))
        .collect::<BTreeMap<_, _>>();
    let faces = mesh
        .faces
        .keys()
        .enumerate()
        .map(|(i, &v)| (v, FaceId(high + 100 + i as u64)))
        .collect::<BTreeMap<_, _>>();
    let edges = mesh
        .edges
        .keys()
        .enumerate()
        .map(|(i, &v)| (v, EdgeId(high + 200 + i as u64)))
        .collect::<BTreeMap<_, _>>();
    mesh.vertices = mesh
        .vertices
        .into_iter()
        .map(|(id, p)| (vertices[&id], p))
        .collect();
    mesh.faces = mesh
        .faces
        .into_iter()
        .map(|(id, mut f)| {
            f.vertices = f.vertices.iter().map(|v| vertices[v]).collect();
            (faces[&id], f)
        })
        .collect();
    mesh.edges = mesh
        .edges
        .into_iter()
        .map(|(id, mut e)| {
            e.vertices = e.vertices.map(|v| vertices[&v]);
            (edges[&id], e)
        })
        .collect();
    mesh.next_id = high + 1000;
    PreciseContentV1 {
        mesh,
        selections: BTreeMap::new(),
        outputs: BTreeMap::new(),
        feature_stack: None,
    }
}
// Frozen pre-optimization oracle: validation order, duplicate semantics and
// diagnostics are intentionally independent of ContentMembership.
fn previous(c: &PreciseContentV1) -> Result<()> {
    if c.selections.len() > 4096 || c.outputs.len() > 4096 {
        return Err(invalid("precise named selection/output budget exceeds4096"));
    }
    if let Some(stack) = &c.feature_stack {
        stack.check()?;
    }
    model(precise::validate(&c.mesh))?;
    let all = entities(&c.mesh);
    for (name, selection) in c.selections.iter().chain(&c.outputs) {
        let unique: BTreeSet<_> = selection.entities.iter().copied().collect();
        if !valid_name(name) || unique.len() != selection.entities.len() || !unique.is_subset(&all)
        {
            return Err(invalid("invalid precise selection/output"));
        }
    }
    Ok(())
}
fn same(c: &PreciseContentV1) {
    let before = serde_json::to_vec(c).unwrap();
    assert_eq!(
        previous(c).map_err(|e| e.to_string()),
        check_content(c).map_err(|e| e.to_string())
    );
    assert_eq!(serde_json::to_vec(c).unwrap(), before);
}
#[test]
fn precise_content_membership_empty_sparse_and_dense_use_the_original_domains() {
    let mut c = content();
    let all = entities(&c.mesh);
    let empty = content_membership_index(&c.mesh, 0);
    assert!(empty.is_none());
    assert!(content_membership_contains(
        &c.mesh,
        &BTreeSet::new(),
        empty.as_ref()
    ));
    let sparse = content_membership_index(&c.mesh, 2);
    assert!(sparse.is_none());
    for entity in all.iter().take(2) {
        assert!(content_membership_contains(
            &c.mesh,
            &BTreeSet::from([*entity]),
            sparse.as_ref()
        ));
    }
    let dense = content_membership_index(&c.mesh, all.len() * 2);
    assert_eq!(dense.as_ref(), Some(&all));
    assert!(content_membership_index(&c.mesh, usize::MAX).is_some());
    assert!(content_membership_contains(&c.mesh, &all, dense.as_ref()));
    c.selections.insert(
        "sparse".into(),
        Selection {
            entities: all.iter().take(2).copied().collect(),
        },
    );
    c.outputs.insert("empty".into(), Selection::default());
    same(&c);
    c.outputs.insert(
        "dense".into(),
        Selection {
            entities: all.iter().rev().copied().collect(),
        },
    );
    same(&c);
}
#[test]
fn precise_content_membership_wrong_domain_dangling_duplicate_and_name_diagnostics_match() {
    let base = content();
    let vertex = *base.mesh.vertices.keys().next().unwrap();
    let face = *base.mesh.faces.keys().next().unwrap();
    let edge = *base.mesh.edges.keys().next().unwrap();
    for entities in [
        vec![EntityRef::Face(FaceId(vertex.0))],
        vec![EntityRef::Edge(EdgeId(face.0))],
        vec![EntityRef::Vertex(VertexId(edge.0))],
        vec![EntityRef::Vertex(VertexId(u64::MAX))],
        vec![EntityRef::Face(FaceId(u64::MAX))],
        vec![EntityRef::Edge(EdgeId(u64::MAX))],
        vec![EntityRef::Vertex(vertex); 2],
    ] {
        for output in [false, true] {
            let mut c = base.clone();
            let target = if output {
                &mut c.outputs
            } else {
                &mut c.selections
            };
            target.insert(
                "bad".into(),
                Selection {
                    entities: entities.clone(),
                },
            );
            same(&c);
            assert_eq!(
                check_content(&c).unwrap_err().to_string(),
                "invalid document: invalid precise selection/output"
            );
            // Exercise the identical rejection through the legacy dense
            // subset path too, with multiple large independent aliases.
            let all = super::entities(&base.mesh).into_iter().collect::<Vec<_>>();
            c.outputs.insert(
                "dense_a".into(),
                Selection {
                    entities: all.clone(),
                },
            );
            c.outputs
                .insert("dense_b".into(), Selection { entities: all });
            same(&c);
        }
    }
    let mut c = base.clone();
    c.selections.insert("".into(), Selection::default());
    same(&c);
    // Geometry still rejects before a bad name; domain keys are never
    // interpreted as coordinates, signed bits or narrowed client numbers.
    c.mesh.vertices.values_mut().next().unwrap()[0] = f64::NAN;
    assert_eq!(
        previous(&c).unwrap_err().to_string(),
        check_content(&c).unwrap_err().to_string()
    );
}
#[test]
fn precise_content_membership_repeated_dense_names_fall_back_and_preserve_signed_zero() {
    let mut c = content();
    for p in c.mesh.vertices.values_mut() {
        if p[0] < 0. {
            p[0] = -0.;
        }
    }
    // This remains a closed rectangular box after moving its negative-X
    // side to exactly zero. Its source signed-zero bits must remain literal.
    let before = c
        .mesh
        .vertices
        .iter()
        .map(|(&id, p)| (id, p.map(f64::to_bits)))
        .collect::<BTreeMap<_, _>>();
    same(&c);
    let entity = EntityRef::Vertex(*c.mesh.vertices.keys().next().unwrap());
    let one = BTreeSet::from([entity]);
    let sparse = content_membership_index(&c.mesh, 1);
    assert!(sparse.is_none());
    assert!(content_membership_contains(&c.mesh, &one, sparse.as_ref()));
    let dense = content_membership_index(&c.mesh, 64);
    assert!(dense.is_some());
    assert!(content_membership_contains(&c.mesh, &one, dense.as_ref()));
    for i in 0..64 {
        c.outputs.insert(
            format!("alias_{i}"),
            Selection {
                entities: vec![entity],
            },
        );
    }
    same(&c);
    assert_eq!(
        before,
        c.mesh
            .vertices
            .iter()
            .map(|(&id, p)| (id, p.map(f64::to_bits)))
            .collect()
    );
}
#[test]
fn precise_content_membership_named_limits_keep_exact_errors() {
    for output in [false, true] {
        let mut c = content();
        let target = if output {
            &mut c.outputs
        } else {
            &mut c.selections
        };
        for i in 0..4096 {
            target.insert(format!("n_{i}"), Selection::default());
        }
        same(&c);
        assert!(check_content(&c).is_ok());
        if output {
            c.outputs.insert("extra".into(), Selection::default());
        } else {
            c.selections.insert("extra".into(), Selection::default());
        }
        same(&c);
        assert_eq!(
            check_content(&c).unwrap_err().to_string(),
            "invalid document: precise named selection/output budget exceeds4096"
        );
    }
}
