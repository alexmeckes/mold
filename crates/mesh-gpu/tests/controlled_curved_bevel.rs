//! Actual GPU recipe materialization; geometry expectations remain independent
//! of CPU/GPU agreement because both executors consume the same CPU plan.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn import(text: &str) -> PolyMesh {
    let mut mesh = obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn fields(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| p.map(|x| x * 0.25))
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [0.2 + 0.05 * p[0], 0.2 + 0.05 * p[1], 0.5, 1.])
                .collect(),
        );
    }
}
fn compare(
    context: &GpuContext,
    executor: &GpuModelExecutor,
    source: &PolyMesh,
    operation: Operation,
) -> (OperationPlan, PolyMesh) {
    let operation = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&operation).unwrap();
    let actual = executor
        .evaluate(context, &operation)
        .unwrap()
        .finish(context)
        .unwrap();
    assert!(actual.stats().constructed_vertices > 0);
    assert!(actual.stats().constructed_faces > 0);
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
    // Provenance is CPU-owned plan metadata. Check that every mapping remains
    // applicable to the actual GPU publication and the original source.
    for (face, parents) in &operation.provenance {
        assert!(actual.mesh().faces.contains_key(face));
        assert!(!parents.is_empty());
        assert!(parents.iter().all(|id| source.faces.contains_key(id)));
    }
    for ids in operation.output_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().faces.contains_key(id)));
    }
    for ids in operation.edge_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().edges.contains_key(id)));
    }
    for ids in operation.vertex_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().vertices.contains_key(id)));
    }
    (operation, actual.mesh().clone())
}
fn actual_executor() -> (GpuContext, GpuModelExecutor) {
    let context = GpuContext::new().expect("actual GPU adapter required; no reference fallback");
    let executor = GpuModelExecutor::new(&context).unwrap();
    eprintln!(
        "curved modeling actual GPU adapter: {:?}; executor: {}",
        context.adapter_info(),
        executor.backend_name()
    );
    (context, executor)
}

fn wedge(curved: bool) -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in 0..5 {
        for x in [-2., 0., 2.] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 4, a + 3));
        }
    }
    let mut source = import(&text);
    for p in source.vertices.values_mut() {
        p[2] = -p[0].abs()
            + if curved {
                0.04 * p[1] * p[1] + 0.03 * p[0] * p[1]
            } else {
                0.
            };
    }
    fields(&mut source);
    let edges = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][0] == 0.)
                .then_some(id)
        })
        .collect();
    (source, edges)
}

fn closed_strip() -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for (radius, z) in [(2., -1.), (2.5, 0.), (2., 1.)] {
        for i in 0..8 {
            let t = i as f64 * std::f64::consts::TAU / 8.;
            text.push_str(&format!(
                "v {} {} {z}\n",
                radius * t.cos(),
                radius * t.sin()
            ));
        }
    }
    for ring in 0..2 {
        for i in 0..8 {
            let a = ring * 8 + i + 1;
            let b = ring * 8 + (i + 1) % 8 + 1;
            text.push_str(&format!("f {a} {b} {} {}\n", b + 8, a + 8));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == 0.)
                .then_some(id)
        })
        .collect();
    (mesh, edges)
}

fn fixture(bent: bool) -> (PolyMesh, Vec<EdgeId>, VertexId) {
    // Full 4x4 mesh leaves twelve untouched quads outside the four-quad star.
    let mut obj = String::new();
    for y in -2..=2 {
        for x in -2..=2 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        if bent {
            p[2] = 0.18 * p[0].abs() + 0.11 * p[1].abs() + 0.03 * p[0] * p[1];
        }
    }
    for (&id, f) in &mut mesh.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 4;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|v| v.map(|x| x * 0.25)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 2.) * 0.25, (p[1] + 2.) * 0.25, 0.5, 1.]
                })
                .collect(),
        );
    }
    let center = *mesh
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 0. && p[1] == 0.)
        .unwrap()
        .0;
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            if !e.vertices.contains(&center) {
                return None;
            }
            let p = mesh.vertices[e.vertices.iter().find(|&&v| v != center).unwrap()];
            ((p[0] == 1. && p[1] == 0.) || (p[0] == 0. && p[1] == 1.)).then_some(id)
        })
        .collect();
    validate(&mesh).unwrap();
    (mesh, edges, center)
}
fn assert_fields(source: &PolyMesh, p: &OperationPlan, mesh: &PolyMesh, material: u32) {
    for id in &p.output_roles["faces"] {
        assert_eq!(mesh.faces[id].material, material);
        assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
        assert!(mesh.game_attributes.uv1.contains_key(id));
        assert!(mesh.game_attributes.colors.contains_key(id));
        for (corner, v) in mesh.faces[id].vertices.iter().enumerate() {
            let point = mesh.vertices[v];
            let color = mesh.game_attributes.colors[id][corner];
            let (offset, scale) = if material == 7 {
                (0.2, 0.05)
            } else {
                (0.5, 0.25)
            };
            assert!((color[0] - (offset + scale * point[0])).abs() < 2e-6);
            assert!((color[1] - (offset + scale * point[1])).abs() < 2e-6);
            assert_eq!(color[2], 0.5);
            assert_eq!(color[3], 1.);
            if p.output_roles["shoulders"].contains(id) {
                let uv = mesh.faces[id].corner_uvs[corner];
                if material == 7 {
                    assert!((uv[0] - point[0]).abs() < 2e-6);
                    assert!((uv[1] - point[1]).abs() < 2e-6);
                }
                for (actual, expected) in mesh.game_attributes.uv1[id][corner]
                    .into_iter()
                    .zip(uv.map(|x| x * 0.25))
                {
                    assert!((actual - expected).abs() < 2e-6);
                }
            }
        }
    }
    for (&id, old) in &source.faces {
        if let Some(f) = mesh.faces.get(&id) {
            assert_eq!(f, old);
            assert_eq!(
                mesh.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(
                mesh.game_attributes.colors[&id],
                source.game_attributes.colors[&id]
            );
        }
    }
    for (&id, edge) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id) {
            assert_eq!(retained, edge);
        }
    }
}
fn section_expected(width: f64, profile: [f64; 2], station: f64) -> [f64; 3] {
    let w = width / 2_f64.sqrt();
    [
        (profile[1] - profile[0]) * w,
        station,
        -(profile[0] + profile[1]) * w,
    ]
}
fn close(actual: [f32; 3], expected: [f64; 3]) {
    for k in 0..3 {
        assert!(
            (f64::from(actual[k]) - expected[k]).abs() < 2e-7,
            "{actual:?} {expected:?}"
        );
    }
}
#[test]
fn actual_gpu_controlled_end_templates_and_smooth_arclength_widths() {
    use controlled_quad_bevel::*;
    let (context, executor) = actual_executor();
    for (ends, cap_count, transition_count) in [
        (
            EndControl::Taper {
                start_length: 2.,
                end_length: 1.,
            },
            0,
            0,
        ),
        (
            EndControl::QuadTransition {
                start_length: 2.,
                end_length: 1.,
            },
            0,
            2,
        ),
        (EndControl::Capped, 2, 0),
    ] {
        let capped = matches!(ends, EndControl::Capped);
        let (source, edges) = wedge(false);
        let profile = vec![[1., 0.], [0.25, 0.25], [0., 1.]];
        let (p, mesh) = compare(
            &context,
            &executor,
            &source,
            Operation::BevelQuadChainControlled {
                edges,
                params: Params {
                    profile: profile.clone(),
                    width: WidthControl::Stations {
                        stations: vec![
                            WidthStation {
                                anchor: StationAnchor::Distance { distance: 0. },
                                width: 0.1,
                            },
                            WidthStation {
                                anchor: StationAnchor::Distance { distance: 4. },
                                width: 0.3,
                            },
                        ],
                        interpolation: Interpolation::SmoothStep,
                    },
                    ends,
                },
            },
        );
        assert_eq!(p.output_roles["end_caps"].len(), cap_count);
        assert_eq!(p.output_roles["transitions"].len(), transition_count);
        assert_eq!(p.output_roles["shoulders"].len(), 8);
        assert_fields(&source, &p, &mesh, 7);
        assert_eq!(
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
            1
        );
        for (station, baseline) in [0.1, 0.13125, 0.2, 0.26875, 0.3].into_iter().enumerate() {
            let taper = if capped {
                1.
            } else {
                (station as f64 / 2.).min(4. - station as f64).min(1.)
            };
            for (j, profile) in profile.iter().enumerate() {
                close(
                    mesh.vertices[&p.vertex_roles[&format!("profile_{j}")][station]],
                    section_expected(baseline * taper, *profile, station as f64),
                );
            }
        }
        assert_eq!(
            mesh.faces
                .values()
                .filter(|f| f.vertices.len() == 3)
                .count(),
            if capped || transition_count > 0 { 0 } else { 4 }
        );
    }
    // Explicitly warped, curved collars materialize with the same fields and
    // outside attachments under actual GPU recipe execution.
    let (source, edges) = wedge(true);
    let (p, mesh) = compare(
        &context,
        &executor,
        &source,
        Operation::BevelQuadChainControlled {
            edges,
            params: Params {
                profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
                width: WidthControl::Constant { width: 0.2 },
                ends: EndControl::QuadTransition {
                    start_length: 1.5,
                    end_length: 1.,
                },
            },
        },
    );
    assert_fields(&source, &p, &mesh, 7);
}
#[test]
fn actual_gpu_periodic_smooth_width_stations_wrap_and_pin() {
    use controlled_quad_bevel::*;
    let (context, executor) = actual_executor();
    let (mut source, edges) = closed_strip();
    fields(&mut source);
    let row = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let (p, mesh) = compare(
        &context,
        &executor,
        &source,
        Operation::BevelQuadChainControlled {
            edges,
            params: Params {
                profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
                width: WidthControl::Stations {
                    stations: vec![
                        WidthStation {
                            anchor: StationAnchor::Vertex { vertex: row[0] },
                            width: 0.1,
                        },
                        WidthStation {
                            anchor: StationAnchor::Vertex { vertex: row[4] },
                            width: 0.3,
                        },
                    ],
                    interpolation: Interpolation::SmoothStep,
                },
                ends: EndControl::Taper {
                    start_length: 0.,
                    end_length: 0.,
                },
            },
        },
    );
    for (i, width) in [(0, 0.1), (2, 0.2), (4, 0.3), (6, 0.2)] {
        let a = mesh.vertices[&p.vertex_roles["rail_left"][i]];
        let b = source.vertices[&row[i]];
        let actual = a
            .iter()
            .zip(b)
            .map(|(a, b)| (f64::from(*a) - f64::from(b)).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((actual - width).abs() < 2e-7);
    }
    assert!(p.output_roles["tips"].is_empty());
    assert_eq!(p.vertex_roles["width_stations"].len(), 6);
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        0
    );
    assert_fields(&source, &p, &mesh, 7);
}
#[test]
fn actual_gpu_adjacent_quad_corner_miter_and_patch_have_independent_positions() {
    use quad_corner_bevel::*;
    let (context, executor) = actual_executor();
    for bent in [false, true] {
        for junction in [Junction::Miter, Junction::Patch] {
            let (source, edges, center) = fixture(bent);
            let profile = vec![
                [1., 0.],
                [0.5625, 0.0625],
                [0.25, 0.25],
                [0.0625, 0.5625],
                [0., 1.],
            ];
            let (p, mesh) = compare(
                &context,
                &executor,
                &source,
                Operation::BevelQuadCorner {
                    edges,
                    params: Params {
                        width: 0.2,
                        profile: profile.clone(),
                        junction,
                    },
                },
            );
            assert!(!mesh.vertices.contains_key(&center));
            assert_fields(&source, &p, &mesh, 4);
            assert_eq!(
                p.output_roles["junction"].len(),
                if junction == Junction::Patch { 4 } else { 0 }
            );
            assert_eq!(p.output_roles["shoulders"].len(), 4);
            assert_eq!(
                mesh.vertices.len() as isize - mesh.edges.len() as isize
                    + mesh.faces.len() as isize,
                1
            );
            if !bent {
                for (j, [l, r]) in profile.iter().copied().enumerate() {
                    let base = 0.2 * (l - r);
                    let q = 1. - l - r;
                    let vertices = &p.vertex_roles[&format!("profile_{j}")];
                    if junction == Junction::Miter || j == 0 || j + 1 == profile.len() {
                        assert_eq!(vertices.len(), 1);
                        close(mesh.vertices[&vertices[0]], [base, base, 0.]);
                    } else {
                        assert_eq!(vertices.len(), 2);
                        for expected in [
                            [base + 0.1 * q, base - 0.1 * q, 0.],
                            [base - 0.1 * q, base + 0.1 * q, 0.],
                        ] {
                            assert!(vertices.iter().any(|v| (0..3).all(|k| {
                                (f64::from(mesh.vertices[v][k]) - expected[k]).abs() < 1e-7
                            })));
                        }
                    }
                }
                let area = mesh
                    .faces
                    .values()
                    .map(|f| {
                        face_triangles(&mesh, f)
                            .unwrap()
                            .into_iter()
                            .map(|t| {
                                let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
                                let z = (f64::from(b[0]) - f64::from(a[0]))
                                    * (f64::from(c[1]) - f64::from(a[1]))
                                    - (f64::from(b[1]) - f64::from(a[1]))
                                        * (f64::from(c[0]) - f64::from(a[0]));
                                assert!(z > 0.);
                                z * 0.5
                            })
                            .sum::<f64>()
                    })
                    .sum::<f64>();
                assert!((area - 16.).abs() < 1e-6);
            }
        }
    }
}
