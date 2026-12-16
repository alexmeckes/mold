//! Connected coplanar region editing, including multiply connected boundaries.
use super::*;
/// Transfer policy for bounded connected planar region edits.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RegionAttributePolicy {
    /// Keep the historical region channel and protected-edge restrictions.
    #[default]
    Legacy,
    /// Retain cap corner samples and author separate unit charts for each wall.
    GeneratedCharts,
    /// Retain cap corner samples and author separate unit charts for each wall,
    /// insetting ONLY the outer boundary ring while leaving interior hole rings untouched.
    GeneratedChartsOuterOnly,
}
impl RegionAttributePolicy {
    pub fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }
    pub fn is_outer_only(&self) -> bool {
        *self == Self::GeneratedChartsOuterOnly
    }
}
pub(crate) struct Region {
    pub(crate) faces: BTreeSet<FaceId>,
    pub(crate) rings: Vec<Vec<VertexId>>,
    pub(crate) owners: BTreeMap<[VertexId; 2], FaceId>,
    pub(crate) uv: BTreeMap<VertexId, [f32; 2]>,
    pub(crate) normal: [f64; 3],
    pub(crate) hole_names: Vec<String>,
}
fn outer_ring_normal(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let outer_end = f
        .hole_starts
        .first()
        .map_or(f.vertices.len(), |&s| s as usize);
    if outer_end < 3 || outer_end > f.vertices.len() {
        return Err(invalid("degenerate polygon"));
    }
    let origin = *m
        .vertices
        .get(&f.vertices[0])
        .ok_or_else(|| invalid("missing face vertex"))?;
    let mut n = [0.0f64; 3];
    for i in 1..outer_end - 1 {
        let a = *m
            .vertices
            .get(&f.vertices[i])
            .ok_or_else(|| invalid("missing face vertex"))?;
        let b = *m
            .vertices
            .get(&f.vertices[i + 1])
            .ok_or_else(|| invalid("missing face vertex"))?;
        let c = cross(sub(a, origin), sub(b, origin));
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    let length = dot(n, n).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    Ok(n)
}
pub(crate) fn region(
    m: &PolyMesh,
    ids: &[FaceId],
    retain_internal_charts: bool,
) -> Result<Region, ModelError> {
    let faces = select_faces(m, ids)?;
    if faces.len() > 1024 {
        return Err(unsupported("region exceeds 1024 selected faces"));
    }
    let first = &m.faces[faces.first().unwrap()];
    let p0 = *m
        .vertices
        .get(&first.vertices[0])
        .ok_or_else(|| invalid("missing face vertex"))?;
    let n = outer_ring_normal(m, first)?;
    let normal = n.map(|x| x / dot(n, n).sqrt());
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    let mut uv = BTreeMap::new();
    let extent = faces
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter())
        .map(|v| {
            let d = sub(m.vertices[v], p0);
            dot(d, d).sqrt()
        })
        .fold(0f64, f64::max);
    for &id in &faces {
        let f = &m.faces[&id];
        if f.quad_diagonal.is_some() || f.material != first.material || f.shading != first.shading {
            return Err(unsupported(
                "region requires ordinary faces with one material and shading policy",
            ));
        }
        for (i, v) in f.vertices.iter().enumerate() {
            if dot(sub(m.vertices[v], p0), normal).abs() > extent.max(1e-20) * 1e-7 {
                return Err(unsupported("region must be coplanar"));
            }
            if uv
                .insert(*v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
                && !retain_internal_charts
            {
                return Err(unsupported("region cannot cross a corner UV discontinuity"));
            }
        }
        if dot(outer_ring_normal(m, f)?, normal) <= 0. {
            return Err(unsupported("region faces must have consistent normals"));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let mut reached = BTreeSet::from([*faces.first().unwrap()]);
    loop {
        let old = reached.len();
        for v in incidence.values() {
            if v.iter().any(|(f, _, _)| reached.contains(f)) {
                reached.extend(v.iter().map(|(f, _, _)| *f));
            }
        }
        if old == reached.len() {
            break;
        }
    }
    if reached != faces {
        return Err(unsupported("region must be connected through edges"));
    }
    if !retain_internal_charts {
        let protected: std::collections::HashSet<[VertexId; 2]> = m
            .edges
            .values()
            .filter(|e| e.seam || e.crease > 0.)
            .map(|e| key(e.vertices))
            .collect();
        for (pair, v) in &incidence {
            if v.len() == 2 && protected.contains(pair) {
                return Err(unsupported("region cannot remove protected internal edges"));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for v in incidence.values().filter(|v| v.len() == 1) {
        let (id, a, b) = v[0];
        if next.insert(a, b).is_some() {
            return Err(unsupported("region boundary branches"));
        }
        owners.insert(key([a, b]), id);
    }
    if next.is_empty() {
        return Err(unsupported("region has no boundary"));
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut cursor = start;
        loop {
            ring.push(cursor);
            cursor = next
                .remove(&cursor)
                .ok_or_else(|| unsupported("region boundary is open or pinched"))?;
            if cursor == start {
                break;
            }
        }
        if !(3..=64).contains(&ring.len()) {
            return Err(unsupported("region boundary requires 3..64 vertices"));
        }
        rings.push(ring);
    }
    if rings.len() > 17 {
        return Err(unsupported("region supports at most 16 holes"));
    }
    let signed = |r: &Vec<VertexId>| {
        r.iter()
            .enumerate()
            .map(|(i, a)| {
                dot(
                    cross(
                        sub(m.vertices[a], p0),
                        sub(m.vertices[&r[(i + 1) % r.len()]], p0),
                    ),
                    normal,
                )
            })
            .sum::<f64>()
    };
    let outer = rings
        .iter()
        .enumerate()
        .filter(|(_, r)| signed(r) > 0.)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if outer.len() != 1 {
        return Err(unsupported("region requires one outer boundary"));
    }
    rings.swap(0, outer[0]);
    let hole_names = rings
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, r)| {
            let vertices = r.iter().copied().collect::<BTreeSet<_>>();
            let mut name = None;
            for id in &faces {
                let f = &m.faces[id];
                for (h, range) in f.ring_ranges().unwrap().iter().skip(1).enumerate() {
                    if f.vertices[range.clone()]
                        .iter()
                        .copied()
                        .collect::<BTreeSet<_>>()
                        == vertices
                    {
                        name = Some(f.hole_names[h].clone());
                    }
                }
            }
            name.unwrap_or_else(|| format!("region_hole_{i}"))
        })
        .collect::<Vec<_>>();
    if hole_names.iter().collect::<BTreeSet<_>>().len() != hole_names.len() {
        return Err(unsupported("region has ambiguous duplicate hole names"));
    }
    Ok(Region {
        faces,
        rings,
        owners,
        uv,
        normal,
        hole_names,
    })
}

/// Inset merges selected faces. Its cap has one corner per boundary vertex,
/// so every selected source corner at a shared vertex must agree exactly.
/// Extrusion retains every selected corner and only requires channel presence.
fn optional_samples<const N: usize>(
    source: &PolyMesh,
    faces: &BTreeSet<FaceId>,
    channel: &BTreeMap<FaceId, Vec<[f32; N]>>,
    inset: bool,
) -> Result<Option<BTreeMap<VertexId, [f32; N]>>, ModelError> {
    let present = faces.iter().filter(|id| channel.contains_key(id)).count();
    if present == 0 {
        return Ok(None);
    }
    if present != faces.len() {
        return Err(unsupported(
            "generated region charts require all-or-none UV1/colors on selected faces",
        ));
    }
    let mut samples = BTreeMap::new();
    for id in faces {
        for (&v, &value) in source.faces[id].vertices.iter().zip(&channel[id]) {
            if samples.insert(v, value).is_some_and(|old| old != value) && inset {
                return Err(unsupported(
                    "region inset cannot merge ambiguous UV1/color source corners",
                ));
            }
        }
    }
    Ok(Some(samples))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[FaceId],
    distance: f32,
    inset: bool,
    attribute_policy: RegionAttributePolicy,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !distance.is_finite() || distance == 0. || (inset && distance < 0.) {
        return Err(invalid(
            "region requires nonzero finite distance; inset distance must be positive",
        ));
    }
    let generated = !attribute_policy.is_legacy();
    let outer_only = inset && attribute_policy.is_outer_only();
    let r = region(source, ids, generated && !inset)?;
    let (uv1, colors) = if generated {
        (
            optional_samples(source, &r.faces, &source.game_attributes.uv1, inset)?,
            optional_samples(source, &r.faces, &source.game_attributes.colors, inset)?,
        )
    } else {
        (None, None)
    };
    let sf = &source.faces[r.faces.first().unwrap()];
    let selected_vertices = r
        .faces
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let moving = if outer_only {
        r.rings[0].iter().copied().collect::<BTreeSet<_>>()
    } else if inset {
        r.rings.iter().flatten().copied().collect::<BTreeSet<_>>()
    } else {
        selected_vertices
    };
    let mut target = BTreeMap::new();
    if inset {
        let inset_rings = if outer_only {
            &r.rings[..1]
        } else {
            &r.rings[..]
        };
        for ring in inset_rings {
            for i in 0..ring.len() {
                let a = source.vertices[&ring[(i + ring.len() - 1) % ring.len()]];
                let b = source.vertices[&ring[i]];
                let c = source.vertices[&ring[(i + 1) % ring.len()]];
                let inward = |a, b| {
                    let d = sub(b, a);
                    let u = d.map(|v| v / dot(d, d).sqrt());
                    cross(r.normal, u)
                };
                let na = inward(a, b);
                let nb = inward(b, c);
                let denominator = 1. + dot(na, nb);
                if denominator < 1e-8 {
                    return Err(unsupported("region inset has an ambiguous miter"));
                }
                target.insert(
                    ring[i],
                    std::array::from_fn(|k| {
                        f64::from(b[k]) + f64::from(distance) * (na[k] + nb[k]) / denominator
                    }),
                );
            }
            // Reject medial-axis transitions before rebuilding the cap.
            for i in 0..ring.len() {
                let a = ring[i];
                let b = ring[(i + 1) % ring.len()];
                let d = sub(source.vertices[&b], source.vertices[&a]);
                let q = std::array::from_fn(|k| target[&b][k] - target[&a][k]);
                if dot(d, q) <= 0. {
                    return Err(unsupported(
                        "region inset collapses or reverses a boundary edge",
                    ));
                }
            }
        }
    } else {
        for &v in &moving {
            target.insert(
                v,
                std::array::from_fn(|k| {
                    f64::from(source.vertices[&v][k]) + r.normal[k] * f64::from(distance)
                }),
            );
        }
    }
    let mut mapped = BTreeMap::new();
    for &v in &moving {
        let p = target[&v];
        let q = p.map(|x| x as f32);
        if p.iter().zip(q).any(|(a, b)| {
            !b.is_finite()
                || a.abs() > f64::from(distance.abs()) * 1e8
                || (a - f64::from(b)).abs() > f64::from(distance.abs()) * 2e-6
        }) {
            return Err(unsupported(
                "region construction exceeds distance-relative f32 precision bound",
            ));
        }
        let id = add_vertex(out, q)?;
        mapped.insert(v, id);
        recipes.insert(
            id,
            PositionRecipe {
                vertex: id,
                terms: vec![],
                matrix: IDENTITY,
                offset: q,
            },
        );
    }
    let mut roles = BTreeMap::new();
    if inset {
        for f in &r.faces {
            out.faces.remove(f);
            if generated {
                out.game_attributes.uv1.remove(f);
                out.game_attributes.colors.remove(f);
            }
        }
        let mapped_ref = &mapped;
        let vs = r
            .rings
            .iter()
            .enumerate()
            .flat_map(|(ring_index, ring)| {
                ring.iter().map(move |v| {
                    if outer_only && ring_index > 0 {
                        *v
                    } else {
                        mapped_ref[v]
                    }
                })
            })
            .collect::<Vec<_>>();
        let uv = r.rings.iter().flatten().map(|v| r.uv[v]).collect();
        let cap = add_face(out, vs, uv, sf.material)?;
        let f = out.faces.get_mut(&cap).unwrap();
        f.shading = sf.shading;
        f.hole_names = r.hole_names.clone();
        let mut n = r.rings[0].len();
        for ring in r.rings.iter().skip(1) {
            f.hole_starts.push(n as u32);
            n += ring.len();
        }
        if let Some(samples) = &uv1 {
            out.game_attributes
                .uv1
                .insert(cap, r.rings.iter().flatten().map(|v| samples[v]).collect());
        }
        if let Some(samples) = &colors {
            out.game_attributes
                .colors
                .insert(cap, r.rings.iter().flatten().map(|v| samples[v]).collect());
        }
        provenance.insert(cap, r.faces.iter().copied().collect());
        roles.insert("cap".into(), vec![cap]);
        roles.insert("inset".into(), vec![cap]);
    } else {
        for &id in &r.faces {
            let f = out.faces.get_mut(&id).unwrap();
            f.vertices.iter_mut().for_each(|v| *v = mapped[v]);
            provenance.insert(id, vec![id]);
        }
        roles.insert("cap".into(), r.faces.iter().copied().collect());
        roles.insert("top".into(), r.faces.iter().copied().collect());
    }
    let mut sides = vec![];
    let wall_rings = if outer_only {
        &r.rings[..1]
    } else {
        &r.rings[..]
    };
    for (ring_index, ring) in wall_rings.iter().enumerate() {
        let mut wall = vec![];
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            let owner = r.owners[&key([a, b])];
            let id = add_face(
                out,
                vec![a, b, mapped[&b], mapped[&a]],
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                sf.material,
            )?;
            out.faces.get_mut(&id).unwrap().shading = sf.shading;
            if uv1.is_some() {
                out.game_attributes
                    .uv1
                    .insert(id, out.faces[&id].corner_uvs.clone());
            }
            if colors.is_some() {
                let parent = &source.faces[&owner];
                let values = &source.game_attributes.colors[&owner];
                let sample = |v| values[parent.vertices.iter().position(|&p| p == v).unwrap()];
                out.game_attributes
                    .colors
                    .insert(id, vec![sample(a), sample(b), sample(b), sample(a)]);
            }
            provenance.insert(id, vec![owner]);
            wall.push(id);
            sides.push(id);
        }
        if ring_index == 0 {
            roles.insert("outer_walls".into(), wall);
        } else {
            roles.insert(format!("hole_walls.{}", r.hole_names[ring_index - 1]), wall);
        }
    }
    roles.insert(
        if inset { "rim" } else { "side_faces" }.into(),
        sides.clone(),
    );
    if generated {
        generated_edges(source, out, &r, &mapped, &sides)?;
    }
    roles.insert("sides".into(), sides);
    prune(out);
    Ok(roles)
}

pub(crate) fn generated_edges(
    source: &PolyMesh,
    out: &mut PolyMesh,
    r: &Region,
    mapped: &BTreeMap<VertexId, VertexId>,
    sides: &[FaceId],
) -> Result<(), ModelError> {
    // Rebuilding here installs policies before the common planner's rebuild;
    // surviving edges, including all remote IDs and attributes, are retained.
    rebuild_edges(out)?;
    let inherited = source
        .edges
        .values()
        .filter_map(|edge| {
            Some((
                key([
                    *mapped.get(&edge.vertices[0])?,
                    *mapped.get(&edge.vertices[1])?,
                ]),
                (edge.seam, edge.crease),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    let mut seams = BTreeSet::new();
    // Each generated quad owns a chart even when two numeric endpoints happen
    // to agree. Its complete perimeter is therefore an explicit seam.
    for id in sides {
        let face = &out.faces[id];
        for (i, j) in face.boundary_corner_pairs()? {
            seams.insert(key([face.vertices[i], face.vertices[j]]));
        }
    }
    let mut charts = BTreeMap::new();
    for (&id, face) in &out.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let pair = key([face.vertices[i], face.vertices[j]]);
            let (i, j) = if pair[0] == face.vertices[i] {
                (i, j)
            } else {
                (j, i)
            };
            let uv0 = [face.corner_uvs[i], face.corner_uvs[j]];
            let uv1 = out.game_attributes.uv1.get(&id).map(|v| [v[i], v[j]]);
            if charts
                .insert(pair, (uv0, uv1, id))
                .is_some_and(|(a, b, other)| {
                    (a, b) != (uv0, uv1) && (r.faces.contains(&id) || r.faces.contains(&other))
                })
            {
                seams.insert(pair);
            }
        }
    }
    for edge in out.edges.values_mut() {
        let pair = key(edge.vertices);
        if let Some(&(seam, crease)) = inherited.get(&pair) {
            edge.seam = seam;
            edge.crease = crease;
        }
        if seams.contains(&pair) {
            edge.seam = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring_diameter(mesh: &PolyMesh, ring: &[VertexId]) -> f64 {
        let mut max_d2 = 0.0f64;
        for (i, a) in ring.iter().enumerate() {
            let pa = mesh.vertices[a];
            for b in &ring[i + 1..] {
                let d = sub(mesh.vertices[b], pa);
                max_d2 = max_d2.max(dot(d, d));
            }
        }
        max_d2.sqrt()
    }

    #[test]
    fn nema23_outer_only_inset_preserves_holes_and_supports_chamfer() {
        let profile_plan = crate::plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::RoundedRectangle {
                        center: [0.0, 0.0],
                        size: [56.4, 56.4],
                        radius: 6.0,
                        segments: 8,
                    },
                    holes: vec![
                        ProfileHole {
                            name: "center".into(),
                            shape: ProfileShape::Circle {
                                center: [0.0, 0.0],
                                radius: 11.0,
                                segments: 32,
                            },
                        },
                        ProfileHole {
                            name: "corner_pp".into(),
                            shape: ProfileShape::Circle {
                                center: [23.57, 23.57],
                                radius: 2.6,
                                segments: 16,
                            },
                        },
                        ProfileHole {
                            name: "corner_np".into(),
                            shape: ProfileShape::Circle {
                                center: [-23.57, 23.57],
                                radius: 2.6,
                                segments: 16,
                            },
                        },
                        ProfileHole {
                            name: "corner_nn".into(),
                            shape: ProfileShape::Circle {
                                center: [-23.57, -23.57],
                                radius: 2.6,
                                segments: 16,
                            },
                        },
                        ProfileHole {
                            name: "corner_pn".into(),
                            shape: ProfileShape::Circle {
                                center: [23.57, -23.57],
                                radius: 2.6,
                                segments: 16,
                            },
                        },
                    ],
                },
            }),
        )
        .unwrap();
        let profile_mesh = crate::evaluate_reference(&profile_plan).unwrap();
        let base_face = *profile_mesh.faces.keys().next().unwrap();

        let extrude_plan = crate::plan(
            &profile_mesh,
            &Operation::ExtrudeProfile {
                face: base_face,
                height: 12.0,
            },
        )
        .unwrap();
        let extruded = crate::evaluate_reference(&extrude_plan).unwrap();
        let top = extrude_plan.output_roles["top"][0];
        let top_face = &extruded.faces[&top];
        let top_ranges = top_face.ring_ranges().unwrap();
        assert_eq!(top_ranges.len(), 6);

        let original_outer: Vec<VertexId> = top_face.vertices[top_ranges[0].clone()].to_vec();
        let original_holes = top_ranges
            .iter()
            .skip(1)
            .enumerate()
            .map(|(h, range)| {
                let ring = &top_face.vertices[range.clone()];
                let verts: BTreeSet<VertexId> = ring.iter().copied().collect();
                let positions: BTreeMap<VertexId, [f32; 3]> =
                    ring.iter().map(|&v| (v, extruded.vertices[&v])).collect();
                let diam = ring_diameter(&extruded, ring);
                (top_face.hole_names[h].clone(), verts, positions, diam)
            })
            .collect::<Vec<_>>();

        // Standard GeneratedCharts insets both outer and hole rings by 0.8 mm each
        // (1.6 mm total > 1.463 mm corner land) and must fail.
        assert!(
            crate::plan(
                &extruded,
                &Operation::InsetRegion {
                    faces: vec![top],
                    distance: 0.8,
                    attribute_policy: RegionAttributePolicy::GeneratedCharts,
                },
            )
            .is_err()
        );

        // GeneratedChartsOuterOnly insets only the outer perimeter and succeeds cleanly.
        let inset_plan = crate::plan(
            &extruded,
            &Operation::InsetRegion {
                faces: vec![top],
                distance: 0.8,
                attribute_policy: RegionAttributePolicy::GeneratedChartsOuterOnly,
            },
        )
        .unwrap();
        let inset_mesh = crate::evaluate_reference(&inset_plan).unwrap();
        validate(&inset_mesh).unwrap();

        assert_eq!(inset_plan.output_roles["rim"].len(), original_outer.len());
        assert!(
            !inset_plan
                .output_roles
                .keys()
                .any(|k| k.starts_with("hole_walls."))
        );

        let cap_id = inset_plan.output_roles["cap"][0];
        let cap_face = &inset_mesh.faces[&cap_id];
        let cap_ranges = cap_face.ring_ranges().unwrap();
        assert_eq!(cap_ranges.len(), 6);
        assert_eq!(cap_face.hole_names.len(), 5);

        for (name, orig_verts, orig_positions, orig_diam) in &original_holes {
            let h = cap_face
                .hole_names
                .iter()
                .position(|n| n == name)
                .expect("hole name preserved");
            let cap_ring = &cap_face.vertices[cap_ranges[h + 1].clone()];
            let cap_verts: BTreeSet<VertexId> = cap_ring.iter().copied().collect();
            assert_eq!(&cap_verts, orig_verts);
            for (&v, &orig_pos) in orig_positions {
                assert_eq!(inset_mesh.vertices[&v], orig_pos);
            }
            assert!((ring_diameter(&inset_mesh, cap_ring) - orig_diam).abs() < 1e-12);
        }

        // Translating the original outer ring down by -0.8 produces a valid,
        // watertight 0.8 mm chamfered top perimeter with zero self-intersections.
        let chamfer_plan = crate::plan(
            &inset_mesh,
            &Operation::Transform {
                vertices: original_outer.clone(),
                matrix: IDENTITY,
                offset: [0.0, 0.0, -0.8],
            },
        )
        .unwrap();
        let chamfered = crate::evaluate_reference(&chamfer_plan).unwrap();
        validate(&chamfered).unwrap();
        assert!(chamfer_plan.edge_roles["boundary"].is_empty());

        // Verify watertight edge incidence (every edge shared by exactly 2 faces).
        let mut edge_counts: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
        for f in chamfered.faces.values() {
            f.for_each_boundary_edge(|e| {
                *edge_counts.entry(key(e)).or_insert(0) += 1;
            })
            .unwrap();
        }
        assert!(edge_counts.values().all(|&c| c == 2));

        for &v in &original_outer {
            assert!((chamfered.vertices[&v][2] - 11.2).abs() < 1e-5);
        }
        for (_, orig_verts, orig_positions, _) in &original_holes {
            for &v in orig_verts {
                assert_eq!(chamfered.vertices[&v], orig_positions[&v]);
            }
        }
    }

    #[test]
    fn outer_only_matches_generated_charts_on_hole_free_face() {
        let mut box_mesh = PolyMesh::default();
        primitive_mesh(
            &mut box_mesh,
            &Primitive::Box {
                size: [4.0, 4.0, 4.0],
            },
        )
        .unwrap();
        rebuild_edges(&mut box_mesh).unwrap();
        let face = *box_mesh.faces.keys().next().unwrap();
        let plan_std = crate::plan(
            &box_mesh,
            &Operation::InsetRegion {
                faces: vec![face],
                distance: 0.5,
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
            },
        )
        .unwrap();
        let plan_outer = crate::plan(
            &box_mesh,
            &Operation::InsetRegion {
                faces: vec![face],
                distance: 0.5,
                attribute_policy: RegionAttributePolicy::GeneratedChartsOuterOnly,
            },
        )
        .unwrap();
        assert_eq!(plan_std, plan_outer);
    }
}
