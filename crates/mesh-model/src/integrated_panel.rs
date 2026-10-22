//! A recessed, supported panel opening cut into an existing planar solid wall.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub anchor: [f32; 3],
    pub tangent: [f32; 3],
    pub profile: ProfileShape,
    pub exit_face: FaceId,
    pub recess_depth: f32,
    pub lip_width: f32,
    pub gap: f32,
    pub cover_thickness: f32,
    /// Authoring translation along the support normal; assembly subtracts it.
    pub part_spacing: f32,
    /// Material for generated recess walls, support lip and aperture walls.
    pub material: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gasket: Option<panel_seat::Gasket>,
}

struct Parts<'a> {
    mesh: PolyMesh,
    template: &'a PolyMesh,
    floor: FaceId,
    parent: FaceId,
    frame: profile_pocket::Frame,
    tolerance: f64,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
    generated: BTreeSet<VertexId>,
    weights: BTreeMap<VertexId, Vec<(usize, f32)>>,
}
impl Parts<'_> {
    fn audit_height(
        &self,
        a: &[VertexId],
        b: &[VertexId],
        shift_a: f64,
        shift_b: f64,
        expected: f64,
    ) -> Result<(), ModelError> {
        let height = |v| {
            dot(
                std::array::from_fn(|k| {
                    f64::from(self.mesh.vertices[&v][k]) - self.frame.origin[k]
                }),
                self.frame.normal,
            )
        };
        let limit = if expected == 0. {
            self.tolerance
        } else {
            self.tolerance.min(expected.abs() * 1e-5)
        };
        if a.iter().zip(b).any(|(&a, &b)| {
            ((height(a) - shift_a) - (height(b) - shift_b) - expected).abs() > limit
        }) {
            return Err(unsupported(
                "integrated_panel_seat represented thickness/contact plane audit failed",
            ));
        }
        Ok(())
    }
    fn audit_band(
        &self,
        a: &[VertexId],
        b: &[VertexId],
        outline: &[[f32; 2]],
        width: f64,
    ) -> Result<(), ModelError> {
        for i in 0..outline.len() {
            let j = (i + 1) % outline.len();
            let e = [
                f64::from(outline[j][0]) - f64::from(outline[i][0]),
                f64::from(outline[j][1]) - f64::from(outline[i][1]),
            ];
            let a = self.frame.project(self.mesh.vertices[&a[i]]);
            let b = self.frame.project(self.mesh.vertices[&b[i]]);
            let actual = ((a[0] - b[0]) * e[1] - (a[1] - b[1]) * e[0]) / e[0].hypot(e[1]);
            if (actual - width).abs()
                + (a[0].abs() + a[1].abs() + b[0].abs() + b[1].abs() + width) * f64::EPSILON * 64.
                > width * 1e-5
            {
                return Err(unsupported(
                    "integrated_panel_seat world-space fit/support residual width audit failed",
                ));
            }
        }
        Ok(())
    }
    fn ring(&mut self, outline: &[[f32; 2]], z: f64) -> Result<Vec<VertexId>, ModelError> {
        let weights =
            profile_pocket::sample_weights(self.template, self.floor, &self.frame, outline)?;
        outline
            .iter()
            .zip(weights)
            .map(|(p, weights)| {
                let q: [f64; 3] = std::array::from_fn(|k| {
                    self.frame.origin[k]
                        + self.frame.x[k] * f64::from(p[0])
                        + self.frame.y[k] * f64::from(p[1])
                        + self.frame.normal[k] * z
                });
                let represented = q.map(|v| v as f32);
                if represented
                    .iter()
                    .zip(q)
                    .any(|(a, b)| !a.is_finite() || (f64::from(*a) - b).abs() > self.tolerance)
                {
                    return Err(unsupported(
                        "integrated_panel_seat part placement f32 audit failed",
                    ));
                }
                let id = add_vertex(&mut self.mesh, represented)?;
                self.generated.insert(id);
                self.weights.insert(id, weights);
                Ok(id)
            })
            .collect()
    }
    fn face(
        &mut self,
        vertices: Vec<VertexId>,
        uv: Vec<[f32; 2]>,
        material: u32,
        cap: bool,
    ) -> Result<FaceId, ModelError> {
        let template = &self.template.faces[&self.floor];
        let weights = vertices
            .iter()
            .map(|v| self.weights[v].clone())
            .collect::<Vec<_>>();
        let chart = if cap {
            weights
                .iter()
                .map(|w| attribute_transfer::weighted(&template.corner_uvs, w))
                .collect()
        } else {
            uv
        };
        let id = add_face(&mut self.mesh, vertices, chart.clone(), material)?;
        self.mesh.faces.get_mut(&id).unwrap().shading = template.shading;
        if let Some(uv1) = self.template.game_attributes.uv1.get(&self.floor) {
            self.mesh.game_attributes.uv1.insert(
                id,
                if cap {
                    weights
                        .iter()
                        .map(|w| attribute_transfer::weighted(uv1, w))
                        .collect()
                } else {
                    chart
                },
            );
        }
        if let Some(colors) = self.template.game_attributes.colors.get(&self.floor) {
            self.mesh.game_attributes.colors.insert(
                id,
                weights
                    .iter()
                    .map(|w| attribute_transfer::weighted(colors, w))
                    .collect(),
            );
        }
        self.provenance.insert(id, vec![self.parent]);
        Ok(id)
    }
    fn strip(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        material: u32,
    ) -> Result<Vec<FaceId>, ModelError> {
        let mut faces = vec![];
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            let length = |x, y| {
                let d = sub(self.mesh.vertices[&x], self.mesh.vertices[&y]);
                dot(d, d).sqrt() as f32
            };
            let (u, v) = (length(a[i], a[j]), length(a[i], b[i]));
            faces.push(self.face(
                vec![a[i], b[i], b[j], a[j]],
                vec![[0., 0.], [0., v], [u, v], [u, 0.]],
                material,
                false,
            )?);
        }
        Ok(faces)
    }
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    validate(source)?;
    let frame = profile_pocket::frame(source, face, p.anchor, p.tangent)?;
    let exit = source
        .faces
        .get(&p.exit_face)
        .ok_or_else(|| invalid("integrated_panel_seat unknown exit face"))?;
    let thickness = -dot(
        std::array::from_fn(|k| f64::from(source.vertices[&exit.vertices[0]][k]) - frame.origin[k]),
        frame.normal,
    );
    let gasket_height = p.gasket.as_ref().map_or(0., |g| g.thickness);
    let dims = [
        p.recess_depth,
        p.lip_width,
        p.gap,
        p.cover_thickness,
        p.part_spacing,
    ];
    let support = f64::from(p.lip_width) - f64::from(p.gap);
    let top_recess =
        f64::from(p.recess_depth) - f64::from(p.cover_thickness) - f64::from(gasket_height);
    if dims.iter().any(|v| !v.is_finite() || *v <= 0. || *v > 1e6)
        || support <= 0.
        || top_recess < 0.
        || !thickness.is_finite()
        || f64::from(p.recess_depth) >= thickness
        || f64::from(p.part_spacing) <= thickness
        || p.gasket.as_ref().is_some_and(|g| {
            !g.width.is_finite()
                || !g.thickness.is_finite()
                || g.width <= 0.
                || g.thickness <= 0.
                || g.width > 1e6
                || g.thickness > 1e6
                || f64::from(g.width) >= support
        })
    {
        return Err(invalid(
            "integrated_panel_seat requires finite positive dimensions <=1e6, gap < lip_width, cover + gasket <= recess_depth < wall thickness, gasket width + gap < lip_width, and part_spacing > wall thickness",
        ));
    }
    let outline = profile_pocket::outline(&p.profile)?;
    let offset = |distance| -> Result<Vec<[f32; 2]>, ModelError> {
        Ok(offset_profile_loops(std::slice::from_ref(&outline), distance)?.remove(0))
    };
    let aperture = offset(-p.lip_width)?;
    let cover_outline = offset(-p.gap)?;
    let mut residuals = vec![support, thickness - f64::from(p.recess_depth)];
    if top_recess > 0. {
        residuals.push(top_recess);
    }
    if let Some(g) = &p.gasket {
        residuals.push(support - f64::from(g.width));
    }
    let tolerance = dims
        .into_iter()
        .map(f64::from)
        .chain(
            p.gasket
                .iter()
                .flat_map(|g| [f64::from(g.width), f64::from(g.thickness)]),
        )
        .chain(residuals)
        .fold(f64::INFINITY, f64::min)
        * 1e-5;
    let audit_band = |a: &[[f32; 2]], b: &[[f32; 2]], width: f64| -> Result<(), ModelError> {
        for i in 0..outline.len() {
            let j = (i + 1) % outline.len();
            let e = [
                f64::from(outline[j][0]) - f64::from(outline[i][0]),
                f64::from(outline[j][1]) - f64::from(outline[i][1]),
            ];
            let d = [
                f64::from(a[i][0]) - f64::from(b[i][0]),
                f64::from(a[i][1]) - f64::from(b[i][1]),
            ];
            let actual = (d[0] * e[1] - d[1] * e[0]) / e[0].hypot(e[1]);
            if (actual - width).abs() + (d[0].abs() + d[1].abs() + width) * f64::EPSILON * 32.
                > width * 1e-5
            {
                return Err(unsupported(
                    "integrated_panel_seat represented fit/support residual width audit failed",
                ));
            }
        }
        Ok(())
    };
    audit_band(&outline, &cover_outline, f64::from(p.gap))?;
    audit_band(&cover_outline, &aperture, support)?;
    let blind = profile_pocket::build(
        source,
        face,
        &profile_pocket::Params {
            anchor: p.anchor,
            tangent: p.tangent,
            profile: p.profile.clone(),
            termination: profile_pocket::Termination::Blind {
                depth: p.recess_depth,
            },
            name: unused_name(&source.faces[&face], "panel_recess"),
        },
    )?;
    let floor = blind.output_roles["floor"][0];
    let intermediate = evaluate_reference(&blind)?;
    let through = profile_pocket::build(
        &intermediate,
        floor,
        &profile_pocket::Params {
            anchor: p.anchor,
            tangent: p.tangent,
            profile: ProfileShape::Polygon {
                points: aperture.clone(),
            },
            termination: profile_pocket::Termination::Through {
                exit_face: p.exit_face,
            },
            name: unused_name(&source.faces[&p.exit_face], "panel_aperture"),
        },
    )?;
    let mesh = evaluate_reference(&through)?;
    let provenance = through
        .provenance
        .iter()
        .map(|(&id, parents)| {
            let ancestors = parents
                .iter()
                .flat_map(|parent| {
                    blind
                        .provenance
                        .get(parent)
                        .cloned()
                        .unwrap_or_else(|| vec![*parent])
                })
                .collect::<BTreeSet<_>>();
            (id, ancestors.into_iter().collect())
        })
        .collect();
    let mut b = Parts {
        mesh,
        template: &intermediate,
        floor,
        parent: face,
        frame,
        tolerance,
        provenance,
        generated: BTreeSet::new(),
        weights: BTreeMap::new(),
    };
    let recess_walls = blind.output_roles["walls"].clone();
    let aperture_walls = through.output_roles["walls"].clone();
    let lip = through.output_roles["rim"].clone();
    for id in recess_walls.iter().chain(&aperture_walls).chain(&lip) {
        b.mesh.faces.get_mut(id).unwrap().material = p.material;
    }
    // Identify only the affected existing solid; unrelated components survive.
    let mut body_set = BTreeSet::from([face]);
    loop {
        let vertices = body_set
            .iter()
            .flat_map(|id| b.mesh.faces[id].vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        let before = body_set.len();
        body_set.extend(
            b.mesh
                .faces
                .iter()
                .filter(|(_, f)| f.vertices.iter().any(|v| vertices.contains(v)))
                .map(|(&id, _)| id),
        );
        if before == body_set.len() {
            break;
        }
    }
    let body = body_set.into_iter().collect::<Vec<_>>();
    let z = -f64::from(p.recess_depth) + f64::from(gasket_height) + f64::from(p.part_spacing);
    let top = b.ring(&cover_outline, z + f64::from(p.cover_thickness))?;
    let base = b.ring(&cover_outline, z)?;
    b.audit_band(
        &blind.vertex_roles["rim"],
        &base,
        &outline,
        f64::from(p.gap),
    )?;
    b.audit_band(&base, &through.vertex_roles["rim"], &outline, support)?;
    b.audit_height(&top, &base, 0., 0., f64::from(p.cover_thickness))?;
    b.audit_height(
        &base,
        &blind.vertex_roles["floor"],
        f64::from(p.part_spacing),
        0.,
        f64::from(gasket_height),
    )?;
    for &v in &top {
        let actual = dot(
            std::array::from_fn(|k| f64::from(b.mesh.vertices[&v][k]) - b.frame.origin[k]),
            b.frame.normal,
        ) - f64::from(p.part_spacing);
        let limit = if top_recess == 0. {
            tolerance
        } else {
            top_recess * 1e-5
        };
        if actual > tolerance || (actual + top_recess).abs() > limit {
            return Err(unsupported(
                "integrated_panel_seat represented cover top recess audit failed",
            ));
        }
    }
    let material = source.faces[&face].material;
    let mut cover = b.strip(&top, &base, material)?;
    cover.push(b.face(top, vec![], material, true)?);
    cover.push(b.face(base.iter().copied().rev().collect(), vec![], material, true)?);
    let mut gasket = vec![];
    if let Some(g) = &p.gasket {
        let sum = f64::from(p.gap) + f64::from(g.width);
        let rounded = sum as f32;
        if (f64::from(rounded) - sum).abs() > tolerance {
            return Err(unsupported(
                "integrated_panel_seat gasket offset precision audit failed",
            ));
        }
        let inner = offset(-rounded)?;
        audit_band(&cover_outline, &inner, f64::from(g.width))?;
        audit_band(&inner, &aperture, support - f64::from(g.width))?;
        let z = -f64::from(p.recess_depth) + 2. * f64::from(p.part_spacing);
        let rings = [
            b.ring(&cover_outline, z + f64::from(g.thickness))?,
            b.ring(&cover_outline, z)?,
            b.ring(&inner, z)?,
            b.ring(&inner, z + f64::from(g.thickness))?,
        ];
        b.audit_band(&rings[0], &rings[3], &outline, f64::from(g.width))?;
        b.audit_band(
            &rings[3],
            &through.vertex_roles["rim"],
            &outline,
            support - f64::from(g.width),
        )?;
        b.audit_height(&rings[0], &rings[1], 0., 0., f64::from(g.thickness))?;
        b.audit_height(
            &rings[1],
            &blind.vertex_roles["floor"],
            2. * f64::from(p.part_spacing),
            0.,
            0.,
        )?;
        b.audit_height(
            &base,
            &rings[0],
            f64::from(p.part_spacing),
            2. * f64::from(p.part_spacing),
            0.,
        )?;
        for i in 0..4 {
            gasket.extend(b.strip(&rings[i], &rings[(i + 1) % 4], g.material)?);
        }
    }
    rebuild_edges(&mut b.mesh)?;
    for edge in b.mesh.edges.values_mut() {
        if edge.vertices.iter().all(|v| b.generated.contains(v)) {
            edge.seam = true;
            edge.crease = 1.;
        }
    }
    validate(&b.mesh)?;
    spatial::reject_intersections(&b.mesh)?;
    solid_orientation::certify(&b.mesh)?;
    let mut faces = blind.output_roles["faces"]
        .iter()
        .chain(&through.output_roles["faces"])
        .filter(|id| b.mesh.faces.contains_key(id))
        .copied()
        .collect::<BTreeSet<_>>();
    faces.extend(&cover);
    faces.extend(&gasket);
    detail_plan::finish(
        source,
        b.mesh,
        BTreeMap::from([
            ("faces".into(), faces.into_iter().collect()),
            ("body".into(), body),
            ("rim".into(), blind.output_roles["rim"].clone()),
            ("recess_walls".into(), recess_walls),
            ("lip".into(), lip),
            ("aperture_walls".into(), aperture_walls),
            ("exit_rim".into(), through.output_roles["exit_rim"].clone()),
            ("cover".into(), cover),
            ("gasket".into(), gasket),
        ]),
        b.provenance,
    )
}

fn unused_name(face: &PolyFace, prefix: &str) -> String {
    if !face.hole_names.iter().any(|name| name == prefix) {
        return prefix.into();
    }
    (2..)
        .map(|i| format!("{prefix}_{i}"))
        .find(|name| !face.hole_names.contains(name))
        .unwrap()
}
