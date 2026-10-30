//! Authored binary64 XY profile solids with correspondence-preserving physical miters.
use super::*;
use crate::profile_solid::{ProfileSolidLayout, layout};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHole {
    pub name: String,
    pub points: Vec<[f64; 2]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileSource {
    pub outer: Vec<[f64; 2]>,
    /// Publish stable, bounded per-region detail targets for new authored workflows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detail_roles: bool,
    #[serde(default)]
    pub holes: Vec<ProfileHole>,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub shading: FaceShading,
    /// Per authored corner, in outer then hole order. Normalization preserves correspondence.
    #[serde(default)]
    pub colors: Option<Vec<[f32; 4]>>,
    #[serde(default)]
    pub uv1: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Params {
    Draft {
        height: f64,
        top_offset: f64,
    },
    Stepped {
        stations: Vec<ProfileStation>,
    },
    Hollow {
        wall: f64,
        floor: f64,
        stations: Vec<ProfileStation>,
    },
}

type Rings = Vec<Vec<[f64; 2]>>;
// Rank the unordered normalized source-corner triple in colexicographic order.
// This names its immutable domain even if geometry changes the emitted ear order
// or the set of other triangles. A missing triple therefore loses its role
// instead of silently retargeting a downstream detail to another cap triangle.
fn triangle_role_index(mut corners: [usize; 3]) -> usize {
    corners.sort_unstable();
    let [a, b, c] = corners;
    a + b * (b - 1) / 2 + c * (c - 1) * (c - 2) / 6
}
struct Builder<'a> {
    profile: &'a ProfileSource,
    mesh: PreciseMeshV1,
    anchors: BTreeMap<VertexId, [f64; 3]>,
    recipes: Vec<PrecisePositionRecipeV1>,
    roles: BTreeMap<String, Vec<FaceId>>,
    starts: Vec<usize>,
    corner_indices: Vec<usize>,
    original: Vec<[f64; 2]>,
    scale: f64,
}
impl Builder<'_> {
    fn alloc(&mut self) -> Result<u64, ModelError> {
        let id = self.mesh.next_id;
        self.mesh.next_id = id
            .checked_add(1)
            .ok_or_else(|| invalid("ID space exhausted"))?;
        Ok(id)
    }
    fn row(&mut self, rings: &Rings, height: f64) -> Result<Vec<VertexId>, ModelError> {
        let mut ids = vec![];
        for (i, p) in rings.iter().flatten().enumerate() {
            let id = VertexId(self.alloc()?);
            let target = [p[0], p[1], height];
            let anchor = [self.original[i][0], self.original[i][1], 0.];
            let delta = sub(target, anchor);
            let residual = delta.map(|x| x as f32);
            let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
            self.anchors.insert(id, anchor);
            self.recipes.push(PrecisePositionRecipeV1 {
                vertex: id,
                anchor_vertex: id,
                anchor,
                residual,
                offset,
                target,
                max_error: self.scale * 2e-6,
            });
            self.mesh.vertices.insert(id, target);
            ids.push(id);
        }
        Ok(ids)
    }
    fn face(
        &mut self,
        corners: Vec<(VertexId, usize)>,
        cap: bool,
        roles: &[String],
        diagonal: Option<QuadDiagonal>,
    ) -> Result<(), ModelError> {
        let id = FaceId(self.alloc()?);
        let uv = if cap {
            corners
                .iter()
                .map(|(v, _)| {
                    let p = self.mesh.vertices[v];
                    [
                        (p[0] - self.original[0][0]) as f32,
                        (p[1] - self.original[0][1]) as f32,
                    ]
                })
                .collect::<Vec<_>>()
        } else {
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        };
        if cap {
            let [a, b, c] = [uv[0], uv[1], uv[2]].map(|p| p.map(f64::from));
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let p = corners
                .iter()
                .map(|(v, _)| self.mesh.vertices[v])
                .collect::<Vec<_>>();
            let expected = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            if !area.is_finite() || area * expected <= 0. {
                return Err(unsupported(
                    "precise profile cap local UV chart collapses or reverses in f32",
                ));
            }
        }
        self.mesh.faces.insert(
            id,
            PolyFace {
                vertices: corners.iter().map(|c| c.0).collect(),
                corner_uvs: uv,
                material: self.profile.material,
                shading: self.profile.shading,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: diagonal,
            },
        );
        if let Some(colors) = &self.profile.colors {
            self.mesh.game_attributes.colors.insert(
                id,
                corners
                    .iter()
                    .map(|(_, i)| colors[self.corner_indices[*i]])
                    .collect(),
            );
        }
        if self.profile.uv1 {
            self.mesh
                .game_attributes
                .uv1
                .insert(id, self.mesh.faces[&id].corner_uvs.clone());
        }
        self.roles.get_mut("faces").unwrap().push(id);
        for role in roles {
            self.roles.entry(role.clone()).or_default().push(id);
        }
        Ok(())
    }
    fn cap(&mut self, row: &[VertexId], reverse: bool, role: &str) -> Result<(), ModelError> {
        let points = row
            .iter()
            .map(|v| [self.mesh.vertices[v][0], self.mesh.vertices[v][1]])
            .collect::<Vec<_>>();
        let ranges = self
            .starts
            .iter()
            .enumerate()
            .map(|(k, s)| *s..self.starts.get(k + 1).copied().unwrap_or(row.len()))
            .collect::<Vec<_>>();
        for mut t in super::profile_triangulation::triangulate_boundaries(&points, &ranges, 1.)? {
            if reverse {
                t.swap(1, 2);
            }
            let mut roles = vec![role.into()];
            if self.profile.detail_roles {
                let triangle = triangle_role_index(t);
                roles.push(format!("{role}.triangle_{triangle}"));
            }
            self.face(
                t.into_iter().map(|i| (row[i], i)).collect(),
                true,
                &roles,
                None,
            )?;
        }
        Ok(())
    }
    fn join(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        reverse: bool,
        inner: bool,
        station: usize,
    ) -> Result<(), ModelError> {
        for k in 0..self.starts.len() {
            let start = self.starts[k];
            let end = self.starts.get(k + 1).copied().unwrap_or(a.len());
            for i in start..end {
                let j = if i + 1 == end { start } else { i + 1 };
                let mut c = vec![(a[i], i), (a[j], j), (b[j], j), (b[i], i)];
                if reverse {
                    c.reverse();
                }
                let mut roles = vec![format!("station_{station}")];
                if self.profile.detail_roles {
                    roles.push(format!("station_{station}.ring_{k}"));
                }
                if inner {
                    roles.push("inner_walls".into());
                    if self.profile.detail_roles {
                        roles.push(format!("inner_walls.station_{station}.segment_{i}"));
                        if k == 0 {
                            roles.push(format!("inner_wall_{}", i - start));
                        }
                    }
                } else if k == 0 {
                    roles.push("outer_walls".into());
                    if self.profile.detail_roles {
                        roles.push(format!("outer_walls.station_{station}.segment_{i}"));
                        roles.push(format!("outer_wall_{}", i - start));
                    }
                } else {
                    roles.extend([
                        "hole_walls".into(),
                        format!("hole_walls.{}", self.profile.holes[k - 1].name),
                    ]);
                }
                self.face(
                    c,
                    false,
                    &roles,
                    Some(if reverse {
                        QuadDiagonal::OneThree
                    } else {
                        QuadDiagonal::ZeroTwo
                    }),
                )?;
            }
        }
        Ok(())
    }
}

/// Append a solid from immutable authored f64 XY boundaries. Existing mesh content is retained exactly.
pub fn build(
    source: &PreciseMeshV1,
    profile: &ProfileSource,
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    super::validate(source)?;
    let mut rings = vec![profile.outer.clone()];
    rings.extend(profile.holes.iter().map(|h| h.points.clone()));
    let count = rings.iter().map(Vec::len).sum::<usize>();
    if profile.holes.len() > 16
        || count > 64
        || rings.iter().any(|r| !(3..=64).contains(&r.len()))
        || rings.iter().flatten().flatten().any(|x| !x.is_finite())
        || profile.holes.iter().any(|h| {
            h.name.is_empty()
                || h.name.len() > 64
                || !h
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        || profile
            .holes
            .iter()
            .map(|h| &h.name)
            .collect::<BTreeSet<_>>()
            .len()
            != profile.holes.len()
        || profile.colors.as_ref().is_some_and(|c| {
            c.len() != count
                || c.iter()
                    .flatten()
                    .any(|x| !x.is_finite() || !(0. ..=1.).contains(x))
        })
    {
        return Err(invalid(
            "precise profile requires 3..64 total finite corners, <=16 uniquely named holes and valid authored corner colors",
        ));
    }
    let mut corner_indices = vec![];
    let mut starts = vec![];
    let mut cursor = 0;
    for (k, ring) in rings.iter_mut().enumerate() {
        starts.push(cursor);
        let mut indices = (cursor..cursor + ring.len()).collect::<Vec<_>>();
        if (crate::profile_solid::area(ring) > 0.) != (k == 0) {
            ring.reverse();
            indices.reverse();
        }
        cursor += ring.len();
        corner_indices.extend(indices);
    }
    let (s, hollow) = match params {
        Params::Draft { height, top_offset } => (
            vec![
                ProfileStation {
                    height: 0.,
                    offset: 0.,
                },
                ProfileStation {
                    height: *height,
                    offset: *top_offset,
                },
            ],
            None,
        ),
        Params::Stepped { stations } => (stations.clone(), None),
        Params::Hollow {
            wall,
            floor,
            stations,
        } => (stations.clone(), Some((*wall, *floor))),
    };
    let ProfileSolidLayout {
        outer,
        cavity,
        cavity_s,
        scale,
    } = layout(&rings, &s, hollow)?;
    // Validate in the original binary64 domain before any triangulation/recipe construction.
    let points = rings.iter().flatten().copied().collect::<Vec<_>>();
    let ranges = starts
        .iter()
        .enumerate()
        .map(|(k, start)| *start..starts.get(k + 1).copied().unwrap_or(count))
        .collect::<Vec<_>>();
    super::profile_triangulation::check(&points, &ranges)?;
    let mut b = Builder {
        profile,
        mesh: source.clone(),
        anchors: BTreeMap::new(),
        recipes: vec![],
        roles: [
            "faces",
            "top",
            "bottom",
            "outer_walls",
            "hole_walls",
            "inner_walls",
            "rim",
            "floor",
        ]
        .into_iter()
        .map(|name| (name.into(), vec![]))
        .collect(),
        starts,
        corner_indices,
        original: points,
        scale,
    };
    let rows = outer
        .iter()
        .zip(&s)
        .map(|(r, p)| b.row(r, p.height))
        .collect::<Result<Vec<_>, _>>()?;
    for i in 1..rows.len() {
        b.join(&rows[i - 1], &rows[i], false, false, i)?;
    }
    if let Some((_, floor)) = hollow {
        let inner = cavity
            .iter()
            .zip(&cavity_s)
            .map(|(r, p)| b.row(r, p.height))
            .collect::<Result<Vec<_>, _>>()?;
        for i in 1..inner.len() {
            b.join(&inner[i - 1], &inner[i], true, true, i)?;
        }
        if floor > 0. {
            b.cap(&rows[0], true, "bottom")?;
            b.cap(&inner[0], false, "floor")?;
        } else {
            let before = b.roles["faces"].len();
            b.join(&rows[0], &inner[0], true, true, 0)?;
            let ids = b.roles["faces"][before..].to_vec();
            for (name, values) in &mut b.roles {
                if name.starts_with("inner_wall") {
                    values.retain(|id| !ids.contains(id));
                }
            }
            b.roles.insert("bottom".into(), ids);
        }
        let before = b.roles["faces"].len();
        b.join(
            rows.last().unwrap(),
            inner.last().unwrap(),
            false,
            true,
            s.len() - 1,
        )?;
        let rim = b.roles["faces"][before..].to_vec();
        for (name, values) in &mut b.roles {
            if name.starts_with("inner_wall") {
                values.retain(|id| !rim.contains(id));
            }
        }
        if profile.detail_roles {
            let mut cursor = 0;
            for (k, start) in b.starts.iter().enumerate() {
                let end = b.starts.get(k + 1).copied().unwrap_or(count);
                let n = end - start;
                b.roles
                    .insert(format!("rim.ring_{k}"), rim[cursor..cursor + n].to_vec());
                cursor += n;
            }
        }
        b.roles.insert("rim".into(), rim);
    } else {
        b.cap(&rows[0], true, "bottom")?;
        b.cap(rows.last().unwrap(), false, "top")?;
    }
    let old = source
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect();
    super::subdivision::rebuild_edges(&mut b.mesh, &old)?;
    // Cap and wall charts are independently authored; new boundaries are seams.
    for (&id, edge) in &mut b.mesh.edges {
        if !source.edges.contains_key(&id) {
            edge.seam = true;
        }
    }
    let global_scale =
        super::dimensional::feature(&b.mesh, &b.mesh.faces.keys().copied().collect::<Vec<_>>())?;
    for r in &mut b.recipes {
        r.max_error = r.max_error.min(global_scale * 2e-6);
    }
    let plan = PreciseOperationPlanV1 {
        authored_anchors: b.anchors,
        source: source.clone(),
        topology: b.mesh,
        positions: b.recipes,
        geometry_checks: vec![],
        audit: None,
        output_roles: b.roles,
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance: BTreeMap::new(),
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> ProfileSource {
        ProfileSource {
            detail_roles: false,
            outer: vec![[-3., -2.], [3., -2.], [3., 2.], [-3., 2.]],
            holes: vec![],
            material: 7,
            shading: FaceShading::Smooth,
            colors: Some(vec![
                [1., 0., 0., 1.],
                [0., 1., 0., 1.],
                [0., 0., 1., 1.],
                [1., 1., 1., 1.],
            ]),
            uv1: true,
        }
    }
    fn volume(mesh: &PreciseMeshV1) -> f64 {
        super::super::triangles(mesh)
            .unwrap()
            .iter()
            .map(|(_, _, p)| dot(p[0], cross(p[1], p[2])) / 6.)
            .sum()
    }
    fn check_closed(mesh: &PreciseMeshV1) {
        let mut incidence = BTreeMap::new();
        for f in mesh.faces.values() {
            for (a, b) in f.boundary_corner_pairs().unwrap() {
                *incidence
                    .entry(key([f.vertices[a], f.vertices[b]]))
                    .or_insert(0usize) += 1;
            }
        }
        assert!(incidence.values().all(|n| *n == 2));
    }
    #[test]
    fn detail_triangle_roles_retain_corner_domains_across_combined_source_edits() {
        let mut profile = ProfileSource {
            outer: vec![
                [0., 0.],
                [12., 0.],
                [12., 8.],
                [8., 8.],
                [8., 10.],
                [0., 10.],
            ],
            holes: vec![ProfileHole {
                name: "slot".into(),
                points: vec![[3., 3.], [3., 5.], [6., 5.], [6., 3.]],
            }],
            detail_roles: true,
            material: 3,
            shading: FaceShading::Flat,
            colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 10]),
            uv1: true,
        };
        let params = |changed| Params::Hollow {
            wall: if changed { 0.625 } else { 0.5 },
            floor: 0.5,
            stations: vec![
                ProfileStation {
                    height: 0.,
                    offset: 0.,
                },
                ProfileStation {
                    height: 3.,
                    offset: if changed { 0.25 } else { 0.375 },
                },
                ProfileStation {
                    height: 3.,
                    offset: 0.625,
                },
                ProfileStation {
                    height: if changed { 4. } else { 3.5 },
                    offset: 0.625,
                },
            ],
        };
        let baseline = build(&PreciseMeshV1::default(), &profile, &params(false)).unwrap();
        let changed = build(&PreciseMeshV1::default(), &profile, &params(true)).unwrap();
        // Allocation is unchanged by parameter edits, so these vertex triples
        // identify the same normalized source corners independently of geometry.
        let domains = |plan: &PreciseOperationPlanV1| {
            plan.output_roles
                .iter()
                .filter(|(name, _)| name.starts_with("floor.triangle_"))
                .map(|(name, ids)| {
                    assert_eq!(ids.len(), 1);
                    let mut vertices = plan.topology.faces[&ids[0]].vertices.clone();
                    vertices.sort_unstable();
                    (vertices, name.clone())
                })
                .collect::<BTreeMap<_, _>>()
        };
        let baseline_domains = domains(&baseline);
        let changed_domains = domains(&changed);
        let mut shared = 0;
        for (corners, name) in &baseline_domains {
            if let Some(changed_name) = changed_domains.get(corners) {
                assert_eq!(name, changed_name);
                shared += 1;
            }
        }
        assert!(shared >= 2);
        // The opt-in naming contract must not change legacy geometry, fields,
        // recipes or existing output-role membership.
        profile.detail_roles = false;
        let legacy = build(&PreciseMeshV1::default(), &profile, &params(false)).unwrap();
        assert_eq!(legacy.topology, baseline.topology);
        assert_eq!(legacy.positions, baseline.positions);
        assert_eq!(legacy.authored_anchors, baseline.authored_anchors);
        assert_eq!(
            legacy
                .output_roles
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec![
                "bottom",
                "faces",
                "floor",
                "hole_walls",
                "hole_walls.slot",
                "inner_walls",
                "outer_walls",
                "rim",
                "station_1",
                "station_2",
                "station_3",
                "top"
            ]
        );
        for (name, ids) in &legacy.output_roles {
            assert_eq!(ids, &baseline.output_roles[name]);
        }
    }
    #[test]
    fn draft_f64_independent_volume_dimensions_fields_and_constructor_anchors() {
        let mut p = profile();
        p.outer[1][0] = 3.123456789012;
        p.outer[2][0] = p.outer[1][0];
        let width = p.outer[1][0] - p.outer[0][0];
        let height = 2.234567890123;
        let d = 0.134567890123;
        let plan = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Draft {
                height,
                top_offset: d,
            },
        )
        .unwrap();
        let mesh = execute_reference(&plan).unwrap();
        check_closed(&mesh);
        // Integral of (width+2*d*t)*(4+2*d*t), 0 <= t <= 1.
        let expected = height * (width * 4. + d * (width + 4.) + 4. * d * d / 3.);
        assert!((volume(&mesh) - expected).abs() < 1e-11);
        assert!(
            mesh.vertices
                .values()
                .any(|v| v[0] == 3.123456789012 && v[2] == 0.)
        );
        assert!(
            mesh.vertices
                .values()
                .filter(|v| (v[2] - height).abs() < 1e-13)
                .count()
                == 4
        );
        assert!(plan.source.vertices.is_empty());
        assert_eq!(plan.authored_anchors.len(), 8);
        for (id, f) in &mesh.faces {
            assert_eq!(f.material, 7);
            assert_eq!(f.shading, FaceShading::Smooth);
            assert_eq!(mesh.game_attributes.uv1[id], f.corner_uvs);
            for (i, v) in f.vertices.iter().enumerate() {
                let anchor = plan.authored_anchors[v];
                let c = p
                    .outer
                    .iter()
                    .position(|q| [q[0], q[1], 0.] == anchor)
                    .unwrap();
                assert_eq!(
                    mesh.game_attributes.colors[id][i],
                    p.colors.as_ref().unwrap()[c]
                );
            }
        }
        assert_eq!(plan.output_roles["top"].len(), 2);
        assert_eq!(plan.output_roles["bottom"].len(), 2);
    }
    #[test]
    fn named_holes_and_reversed_authored_fields_survive_cap_triangulation() {
        let mut p = profile();
        p.colors = None;
        p.outer.reverse();
        p.holes.push(ProfileHole {
            name: "port".into(),
            points: vec![[-1., -0.5], [1., -0.5], [1., 0.5], [-1., 0.5]],
        });
        let plan = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Draft {
                height: 3.,
                top_offset: 0.,
            },
        )
        .unwrap();
        let mesh = execute_reference(&plan).unwrap();
        check_closed(&mesh);
        assert!((volume(&mesh) - (24. - 2.) * 3.).abs() < 1e-12);
        assert_eq!(plan.output_roles["hole_walls.port"].len(), 4);
        assert_eq!(plan.output_roles["top"].len(), 8);
        assert!(
            mesh.faces
                .values()
                .all(|f| f.hole_starts.is_empty() && (3..=4).contains(&f.vertices.len()))
        );
    }
    #[test]
    fn stepped_and_hollow_analytic_volume_closed_floor_and_open_bottom() {
        let p = profile();
        let s = vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: 0.1,
            },
            ProfileStation {
                height: 3.,
                offset: 0.1,
            },
        ];
        let plan = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Stepped { stations: s },
        )
        .unwrap();
        assert!(
            (volume(&execute_reference(&plan).unwrap()) - (24. + 6.2 * 4.2 * 2.)).abs() < 1e-11
        );
        for floor in [0., 0.234567890123] {
            let wall = 0.345678901234;
            let height = 3.123456789012;
            let plan = build(
                &PreciseMeshV1::default(),
                &p,
                &Params::Hollow {
                    wall,
                    floor,
                    stations: vec![
                        ProfileStation {
                            height: 0.,
                            offset: 0.,
                        },
                        ProfileStation { height, offset: 0. },
                    ],
                },
            )
            .unwrap();
            let mesh = execute_reference(&plan).unwrap();
            check_closed(&mesh);
            let expected = 24. * height - (6. - 2. * wall) * (4. - 2. * wall) * (height - floor);
            assert!((volume(&mesh) - expected).abs() < 1e-11);
            assert_eq!(plan.output_roles["rim"].len(), 4);
            assert_eq!(plan.output_roles["inner_walls"].len(), 4);
            assert_eq!(
                plan.output_roles["floor"].len(),
                if floor == 0. { 0 } else { 2 }
            );
        }
    }
    #[test]
    fn append_preserves_source_ids_fields_and_unrelated_content() {
        let mut p = profile();
        for q in &mut p.outer {
            q[0] += 20.;
        }
        let mut source = PreciseMeshV1::from(
            &crate::evaluate_reference(
                &crate::plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
                )
                .unwrap(),
            )
            .unwrap(),
        );
        let e = source.edges.values_mut().next().unwrap();
        e.seam = true;
        e.crease = 1.;
        let before = source.clone();
        let plan = build(
            &source,
            &p,
            &Params::Draft {
                height: 2.,
                top_offset: 0.1,
            },
        )
        .unwrap();
        let mesh = execute_reference(&plan).unwrap();
        assert_eq!(plan.source, before);
        assert_eq!(source, before);
        for (id, v) in &before.vertices {
            assert_eq!(mesh.vertices[id], *v);
        }
        for (id, f) in &before.faces {
            assert_eq!(mesh.faces[id], *f);
        }
        for (id, e) in &before.edges {
            assert_eq!(mesh.edges[id], *e);
        }
        assert!(
            mesh.edges
                .iter()
                .filter(|(id, _)| !before.edges.contains_key(id))
                .all(|(_, e)| e.seam && e.crease == 0.)
        );
        let mut forged = plan.clone();
        forged
            .authored_anchors
            .insert(VertexId(before.faces.keys().next().unwrap().0), [0.; 3]);
        assert!(validate_plan(&forged).is_err());
        assert!(
            plan.output_roles["faces"]
                .iter()
                .all(|f| f.0 >= before.next_id)
        );
    }
    #[test]
    fn local_cap_uv_preserves_nonf32_origin_and_rejects_chart_collapse() {
        let mut p = profile();
        for q in &mut p.outer {
            q[0] += 1_000_000.123456789;
            q[1] += 123_456.23456789;
        }
        let plan = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Draft {
                height: 2.345678901234,
                top_offset: 0.1,
            },
        )
        .unwrap();
        let mesh = execute_reference(&plan).unwrap();
        assert!(
            mesh.vertices
                .values()
                .any(|v| *v == [p.outer[0][0], p.outer[0][1], 0.])
        );
        assert!(plan.output_roles["bottom"].iter().all(|id| {
            mesh.faces[id]
                .corner_uvs
                .iter()
                .flatten()
                .all(|x| x.abs() < 10.)
        }));
        let mut p = profile();
        p.colors = None;
        p.outer = vec![
            [0., 0.],
            [1e6, 0.],
            [1e6, 1e6 - 0.02],
            [1e6 - 0.02, 1e6],
            [0., 1e6],
        ];
        let err = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Draft {
                height: 1.,
                top_offset: 0.,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("UV chart collapses"), "{err}");
    }
    #[test]
    fn concave_two_holes_keep_authored_f64_without_triangulator_sliver() {
        let shifted = |points: Vec<[f64; 2]>| {
            points
                .into_iter()
                .map(|p| [p[0] + 0.1, p[1] + 1. / 7.])
                .collect()
        };
        let p = ProfileSource {
            detail_roles: false,
            outer: shifted(vec![[0., 0.], [10., 0.], [10., 8.], [5., 6.], [0., 8.]]),
            holes: vec![
                ProfileHole {
                    name: "left".into(),
                    points: shifted(vec![[1., 1.], [1., 2.], [2., 1.]]),
                },
                ProfileHole {
                    name: "right".into(),
                    points: shifted(vec![[7., 1.], [7., 3.], [9., 1.]]),
                },
            ],
            material: 3,
            shading: FaceShading::Smooth,
            colors: None,
            uv1: true,
        };
        let original = p.clone();
        let plan = build(
            &PreciseMeshV1::default(),
            &p,
            &Params::Draft {
                height: 2.25,
                top_offset: 0.,
            },
        )
        .unwrap();
        let mesh = execute_reference(&plan).unwrap();
        assert_eq!(p, original);
        check_closed(&mesh);
        assert_eq!(
            mesh.vertices.len() as i64 - mesh.edges.len() as i64 + mesh.faces.len() as i64,
            -2
        );
        assert!((volume(&mesh) - 151.875).abs() < 1e-10);
        for point in p.outer.iter().chain(p.holes.iter().flat_map(|h| &h.points)) {
            assert!(
                mesh.vertices
                    .values()
                    .any(|v| *v == [point[0], point[1], 0.])
            );
        }
        assert_eq!(plan.output_roles["hole_walls.left"].len(), 3);
        assert_eq!(plan.output_roles["hole_walls.right"].len(), 3);
        assert_eq!(plan.output_roles["top"].len(), 13);
        for id in plan.output_roles["top"]
            .iter()
            .chain(&plan.output_roles["bottom"])
        {
            let face = &mesh.faces[id];
            let [a, b, c] = [face.corner_uvs[0], face.corner_uvs[1], face.corner_uvs[2]]
                .map(|p| p.map(f64::from));
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(area.is_finite() && area.abs() > 0.1);
            assert_eq!(mesh.game_attributes.uv1[id], face.corner_uvs);
        }
    }
    #[test]
    fn rejection_and_forged_authored_anchor_domains() {
        let p = profile();
        let source = PreciseMeshV1::default();
        let draft = Params::Draft {
            height: 2.,
            top_offset: 0.1,
        };
        let plan = build(&source, &p, &draft).unwrap();
        let encoded = serde_json::to_string(&plan).unwrap();
        let duplicate = encoded.replacen(
            "\"authored_anchors\":{",
            "\"authored_anchors\":{\"1\":[-3.0,-2.0,0.0],",
            1,
        );
        assert!(serde_json::from_str::<PreciseOperationPlanV1>(&duplicate).is_err());
        let mut bad = plan.clone();
        let v = *bad.authored_anchors.keys().next().unwrap();
        bad.authored_anchors.get_mut(&v).unwrap()[0] += 1.;
        assert!(validate_plan(&bad).is_err());
        let mut bad = plan.clone();
        bad.authored_anchors
            .insert(VertexId(bad.topology.next_id), [0.; 3]);
        assert!(validate_plan(&bad).is_err());
        let mut bad = plan.clone();
        bad.authored_anchors.remove(&v);
        assert!(validate_plan(&bad).is_err());
        let mut bad = plan.clone();
        bad.positions[0].anchor_vertex = bad.positions[1].vertex;
        assert!(validate_plan(&bad).is_err());
        let mut bad = p.clone();
        bad.outer[0] = bad.outer[1];
        assert!(build(&source, &bad, &draft).is_err());
        let mut bad = p.clone();
        bad.outer[1] = [0., 3.];
        bad.outer[2] = [0., -3.];
        assert!(build(&source, &bad, &draft).is_err());
        let mut bad = p.clone();
        bad.holes.push(ProfileHole {
            name: "outside".into(),
            points: vec![[10., 10.], [11., 10.], [10., 11.]],
        });
        assert!(build(&source, &bad, &draft).is_err());
        for params in [
            Params::Draft {
                height: 0.,
                top_offset: 0.,
            },
            Params::Draft {
                height: 2.,
                top_offset: -3.,
            },
            Params::Hollow {
                wall: 4.,
                floor: 0.,
                stations: vec![
                    ProfileStation {
                        height: 0.,
                        offset: 0.,
                    },
                    ProfileStation {
                        height: 2.,
                        offset: 0.,
                    },
                ],
            },
        ] {
            assert!(build(&source, &p, &params).is_err());
        }
        let mut bad = p.clone();
        for q in &mut bad.outer {
            q[0] += 1e10;
        }
        assert!(build(&source, &bad, &draft).is_err());
        assert_eq!(source, PreciseMeshV1::default());
    }
}
