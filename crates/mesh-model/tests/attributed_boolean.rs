use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn box_mesh(size: [f32; 3]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn uv(p: [f32; 3], i: usize, scale: f32) -> [f32; 2] {
    [
        scale * (p[0] + 2. * p[1] + 3. * p[2]) + 10. * i as f32,
        scale * (-2. * p[0] + p[1] + 4. * p[2]) - 2. * i as f32,
    ]
}
fn color(p: [f32; 3], i: usize) -> [f32; 4] {
    [
        0.5 + p[0] / 64. + i as f32 / 128.,
        0.5 + p[1] / 64.,
        0.5 + p[2] / 64.,
        1.,
    ]
}
fn paint(m: &mut PolyMesh, tex: bool, rgba: bool, scale: f32, material: u32) {
    for (i, (&id, f)) in m.faces.iter_mut().enumerate() {
        f.material = material;
        f.shading = if i % 2 == 0 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
        if tex {
            m.game_attributes.uv1.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| uv(m.vertices[v], i, scale))
                    .collect(),
            );
        }
        if rgba {
            m.game_attributes.colors.insert(
                id,
                f.vertices.iter().map(|v| color(m.vertices[v], i)).collect(),
            );
        }
    }
    for (i, e) in m.edges.values_mut().enumerate() {
        e.seam = i % 2 == 0;
        e.crease = if i % 3 == 0 { 0.375 } else { 0. };
    }
}
fn scene(
    stock_uv: bool,
    tool_uv: bool,
    rgba: bool,
    x: f32,
) -> (PolyMesh, PolyMesh, BTreeMap<String, Vec<FaceId>>) {
    let mut stock = box_mesh([6., 4., 2.]);
    paint(&mut stock, stock_uv, rgba, 0.25, 5);
    let mut tool = box_mesh([2., 2., 2.]);
    paint(&mut tool, tool_uv, rgba, 0.5, 22);
    for p in tool.vertices.values_mut() {
        p[0] += x;
        p[2] += 1.;
    }
    let roles = tool
        .faces
        .keys()
        .enumerate()
        .map(|(i, &id)| (format!("face_{i}"), vec![id]))
        .collect();
    (stock, tool, roles)
}
fn op(kind: BooleanKind, tool: PolyMesh, roles: BTreeMap<String, Vec<FaceId>>) -> Operation {
    Operation::AttributedBooleanSolid {
        kind,
        operand: Box::new(tool),
        operand_roles: roles,
    }
}
fn actual_volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|q| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn geometry_without_optional(m: &PolyMesh) -> PolyMesh {
    let mut m = m.clone();
    m.game_attributes = game::Attributes::default();
    m
}
#[test]
fn real_pocket_all_source_tool_uv_combinations_preserve_geometry_and_exact_origin_charts() {
    for stock_uv in [false, true] {
        for tool_uv in [false, true] {
            for x in [0., 1.] {
                let (stock, tool, roles) = scene(stock_uv, tool_uv, true, x);
                let old = plan(
                    &geometry_without_optional(&stock),
                    &Operation::BooleanSolid {
                        kind: BooleanKind::Difference,
                        operand: Box::new(geometry_without_optional(&tool)),
                        operand_roles: roles.clone(),
                    },
                )
                .unwrap();
                let p = plan(
                    &stock,
                    &op(BooleanKind::Difference, tool.clone(), roles.clone()),
                )
                .unwrap();
                let out = evaluate_reference(&p).unwrap();
                validate(&out).unwrap();
                assert!((actual_volume(&out) - 44.).abs() < 1e-10);
                assert_eq!(
                    geometry_without_optional(&out),
                    geometry_without_optional(&evaluate_reference(&old).unwrap())
                );
                assert_eq!(p.output_roles, old.output_roles);
                assert_eq!(p.edge_roles, old.edge_roles);
                assert_eq!(p.provenance, old.provenance);
                let source_indices = stock
                    .faces
                    .keys()
                    .enumerate()
                    .map(|(i, &id)| (id, i))
                    .collect::<BTreeMap<_, _>>();
                let cut = p.output_roles["cut_surfaces"]
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>();
                assert!(!cut.is_empty());
                for (&fid, f) in &out.faces {
                    let (i, is_tool) = if p.output_roles["source_surfaces"].contains(&fid) {
                        (source_indices[&p.provenance[&fid][0]], false)
                    } else {
                        let origins: Vec<_> = (0..6)
                            .filter(|i| {
                                p.output_roles
                                    .get(&format!("operand.face_{i}"))
                                    .is_some_and(|faces| faces.contains(&fid))
                            })
                            .collect();
                        assert_eq!(origins.len(), 1, "cut face must have one retained origin");
                        (origins[0], true)
                    };
                    assert_eq!(f.material, if is_tool { 22 } else { 5 });
                    assert_eq!(
                        f.shading,
                        if i % 2 == 0 {
                            FaceShading::Smooth
                        } else {
                            FaceShading::Flat
                        }
                    );
                    assert_eq!(
                        out.game_attributes.uv1.contains_key(&fid),
                        if is_tool { tool_uv } else { stock_uv }
                    );
                    for (j, v) in f.vertices.iter().enumerate() {
                        let mut q = out.vertices[v];
                        if is_tool {
                            q[0] -= x;
                            q[2] -= 1.;
                        }
                        if let Some(rows) = out.game_attributes.uv1.get(&fid) {
                            assert_eq!(
                                rows[j].map(f32::to_bits),
                                uv(q, i, if is_tool { 0.5 } else { 0.25 }).map(f32::to_bits)
                            );
                        }
                        assert_eq!(
                            out.game_attributes.colors[&fid][j].map(f32::to_bits),
                            color(q, i).map(f32::to_bits)
                        );
                    }
                }
                let index = spatial::SpatialIndex::new(&out).unwrap();
                assert_eq!(
                    index
                        .ray_cast([f64::from(x), 0., 3.], [0., 0., -1.])
                        .unwrap()
                        .unwrap()
                        .point[2],
                    0.
                );
            }
        }
    }
}
#[test]
fn absent_optional_channels_match_legacy_and_legacy_varying_refusal_stays() {
    let (stock, tool, roles) = scene(false, false, false, 0.);
    for kind in [
        BooleanKind::Union,
        BooleanKind::Difference,
        BooleanKind::Intersection,
    ] {
        let old = plan(
            &stock,
            &Operation::BooleanSolid {
                kind,
                operand: Box::new(tool.clone()),
                operand_roles: roles.clone(),
            },
        )
        .unwrap();
        let new = plan(&stock, &op(kind, tool.clone(), roles.clone())).unwrap();
        assert_eq!(
            serde_json::to_vec(&old.topology).unwrap(),
            serde_json::to_vec(&new.topology).unwrap()
        );
        assert_eq!(old.output_roles, new.output_roles);
        assert_eq!(old.positions, new.positions);
    }
    let (stock, tool, roles) = scene(true, false, false, 0.);
    assert!(
        plan(
            &stock,
            &Operation::BooleanSolid {
                kind: BooleanKind::Difference,
                operand: Box::new(tool),
                operand_roles: roles
            }
        )
        .unwrap_err()
        .to_string()
        .contains("constant channel")
    );
}
fn reject(source: &PolyMesh, op: Operation, needle: &str) {
    let b = serde_json::to_vec(source).unwrap();
    let err = plan(source, &op).unwrap_err();
    assert!(err.to_string().contains(needle), "{err}");
    assert_eq!(b, serde_json::to_vec(source).unwrap());
}
#[test]
fn one_bit_nonaffine_channels_and_partial_rows_reject_atomically() {
    let (mut stock, tool, roles) = scene(true, false, true, 0.);
    let id = *stock.faces.keys().next().unwrap();
    let before = stock.clone();
    let row = &mut stock.game_attributes.uv1.get_mut(&id).unwrap()[3][0];
    *row = f32::from_bits(row.to_bits() + 1);
    reject(
        &stock,
        op(BooleanKind::Difference, tool.clone(), roles.clone()),
        "exactly affine",
    );
    let mut stock = before.clone();
    let row = &mut stock.game_attributes.colors.get_mut(&id).unwrap()[3][1];
    *row = f32::from_bits(row.to_bits() + 1);
    reject(
        &stock,
        op(BooleanKind::Difference, tool.clone(), roles.clone()),
        "exactly affine",
    );
    let mut stock = before;
    stock.game_attributes.uv1.get_mut(&id).unwrap().pop();
    reject(&stock, op(BooleanKind::Difference, tool, roles), "corner");
}

#[test]
fn independent_source_tool_color_presence_is_preserved() {
    for source_colors in [false, true] {
        for tool_colors in [false, true] {
            let (mut source, mut tool, roles) = scene(false, false, true, 0.);
            if !source_colors {
                source.game_attributes.colors.clear();
            }
            if !tool_colors {
                tool.game_attributes.colors.clear();
            }
            let p = plan(&source, &op(BooleanKind::Difference, tool, roles)).unwrap();
            let out = evaluate_reference(&p).unwrap();
            for &f in out.faces.keys() {
                let from_source = p.output_roles["source_surfaces"].contains(&f);
                assert_eq!(
                    out.game_attributes.colors.contains_key(&f),
                    if from_source {
                        source_colors
                    } else {
                        tool_colors
                    }
                );
                assert!(!out.game_attributes.uv1.contains_key(&f));
            }
            assert!((actual_volume(&out) - 44.).abs() < 1e-10);
        }
    }
}
