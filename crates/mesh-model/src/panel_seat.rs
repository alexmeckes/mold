//! Matching stepped receiver, inset cover and optional gasket from one outline.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gasket {
    pub width: f32,
    pub thickness: f32,
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub gap: f32,
    pub recess_depth: f32,
    pub lip_width: f32,
    pub wall_width: f32,
    pub seat_thickness: f32,
    pub cover_thickness: f32,
    /// Authoring separation along +Z. Assembly subtracts this for the cover,
    /// and twice this for the gasket, to place the mating surfaces in contact.
    pub part_spacing: f32,
    pub material: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gasket: Option<Gasket>,
}
struct Builder<'a> {
    mesh: PolyMesh,
    source: &'a PolyMesh,
    parent: FaceId,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
    generated: BTreeSet<VertexId>,
    tolerance: f64,
    descendants: BTreeMap<[VertexId; 2], f32>,
}
impl Builder<'_> {
    fn ring(&mut self, outline: &[[f32; 2]], z: f64) -> Result<Vec<VertexId>, ModelError> {
        let zz = z as f32;
        if !zz.is_finite() || (f64::from(zz) - z).abs() > self.tolerance {
            return Err(unsupported(
                "panel_seat local thickness/placement f32 audit failed",
            ));
        }
        let ids = outline
            .iter()
            .map(|&[x, y]| {
                let id = add_vertex(&mut self.mesh, [x, y, zz])?;
                self.generated.insert(id);
                Ok(id)
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let sf = &self.source.faces[&self.parent];
        for i in 0..ids.len() {
            let j = (i + 1) % ids.len();
            let source_pair = key([sf.vertices[i], sf.vertices[j]]);
            let crease = self
                .source
                .edges
                .values()
                .find(|e| key(e.vertices) == source_pair)
                .map_or(0., |e| e.crease);
            self.descendants.insert(key([ids[i], ids[j]]), crease);
        }
        Ok(ids)
    }
    fn face(
        &mut self,
        ids: Vec<VertexId>,
        corners: Vec<usize>,
        uv: Vec<[f32; 2]>,
        material: u32,
        cap: bool,
    ) -> Result<FaceId, ModelError> {
        let sf = &self.source.faces[&self.parent];
        let uv = if cap {
            corners.iter().map(|&i| sf.corner_uvs[i]).collect()
        } else {
            uv
        };
        let id = add_face(&mut self.mesh, ids, uv.clone(), material)?;
        self.mesh.faces.get_mut(&id).unwrap().shading = sf.shading;
        if let Some(chart) = self.source.game_attributes.uv1.get(&self.parent) {
            self.mesh.game_attributes.uv1.insert(
                id,
                if cap {
                    corners.iter().map(|&i| chart[i]).collect()
                } else {
                    uv
                },
            );
        }
        if let Some(colors) = self.source.game_attributes.colors.get(&self.parent) {
            self.mesh
                .game_attributes
                .colors
                .insert(id, corners.iter().map(|&i| colors[i]).collect());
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
        let mut result = vec![];
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            let length = |x: VertexId, y: VertexId| {
                dot(
                    sub(self.mesh.vertices[&x], self.mesh.vertices[&y]),
                    sub(self.mesh.vertices[&x], self.mesh.vertices[&y]),
                )
                .sqrt() as f32
            };
            let u = length(a[i], a[j]);
            let v = length(a[i], b[i]);
            result.push(self.face(
                vec![a[i], b[i], b[j], a[j]],
                vec![i, i, j, j],
                vec![[0., 0.], [0., v], [u, v], [u, 0.]],
                material,
                false,
            )?);
        }
        Ok(result)
    }
    fn closed_ring(
        &mut self,
        rings: &[Vec<VertexId>],
        material: u32,
    ) -> Result<Vec<FaceId>, ModelError> {
        let mut faces = vec![];
        for i in 0..rings.len() {
            faces.extend(self.strip(&rings[i], &rings[(i + 1) % rings.len()], material)?);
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
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("panel_seat unknown source face"))?;
    let dimensions = [
        p.gap,
        p.recess_depth,
        p.lip_width,
        p.wall_width,
        p.seat_thickness,
        p.cover_thickness,
        p.part_spacing,
    ];
    if dimensions
        .iter()
        .any(|v| !v.is_finite() || *v <= 0. || *v > 1e6)
        || p.gap >= p.lip_width
    {
        return Err(invalid(
            "panel_seat requires positive finite dimensions <=1e6 and gap < lip_width",
        ));
    }
    let gasket_height = p.gasket.as_ref().map_or(0., |g| g.thickness);
    if p.gasket.as_ref().is_some_and(|g| {
        !g.width.is_finite()
            || !g.thickness.is_finite()
            || g.width <= 0.
            || g.thickness <= 0.
            || g.width > 1e6
            || g.thickness > 1e6
            || f64::from(p.gap) + f64::from(g.width) >= f64::from(p.lip_width)
    }) || f64::from(p.cover_thickness) + f64::from(gasket_height) > f64::from(p.recess_depth)
        || p.part_spacing <= p.recess_depth + p.seat_thickness
    {
        return Err(invalid(
            "panel_seat requires cover + gasket thickness <= recess_depth, gasket width + gap < lip_width, and part_spacing > recess_depth + seat_thickness",
        ));
    }
    if !(3..=64).contains(&sf.vertices.len())
        || !sf.hole_starts.is_empty()
        || sf.quad_diagonal.is_some()
        || sf.vertices.iter().any(|v| source.vertices[v][2] != 0.)
        || source
            .faces
            .iter()
            .any(|(&id, f)| id != face && f.vertices.iter().any(|v| sf.vertices.contains(v)))
    {
        return Err(unsupported(
            "panel_seat requires one isolated CCW XY z=0 simple outline face, 3..64 corners, no holes or diagonal",
        ));
    }
    let outline = sf
        .vertices
        .iter()
        .map(|v| {
            let q = source.vertices[v];
            [q[0], q[1]]
        })
        .collect::<Vec<_>>();
    let area: f64 = (0..outline.len())
        .map(|i| {
            let origin = outline[0].map(f64::from);
            let a = std::array::from_fn::<_, 2, _>(|k| f64::from(outline[i][k]) - origin[k]);
            let b = std::array::from_fn::<_, 2, _>(|k| {
                f64::from(outline[(i + 1) % outline.len()][k]) - origin[k]
            });
            a[0] * b[1] - a[1] * b[0]
        })
        .sum();
    if area <= 0. {
        return Err(unsupported("panel_seat outline must wind CCW"));
    }
    let offset = |d| -> Result<Vec<[f32; 2]>, ModelError> {
        Ok(offset_profile_loops(std::slice::from_ref(&outline), d)?.remove(0))
    };
    let outer = offset(p.wall_width)?;
    let aperture = offset(-p.lip_width)?;
    let cover_outline = offset(-p.gap)?;
    // Audit the difference between independently rounded offsets against each
    // residual width itself. A large lip must not hide a vanished support band.
    let audit_band = |a: &[[f32; 2]], b: &[[f32; 2]], width: f64| -> Result<(), ModelError> {
        for i in 0..outline.len() {
            let j = (i + 1) % outline.len();
            let e = std::array::from_fn::<_, 2, _>(|k| {
                f64::from(outline[j][k]) - f64::from(outline[i][k])
            });
            let length = e[0].hypot(e[1]);
            let d = std::array::from_fn::<_, 2, _>(|k| f64::from(a[i][k]) - f64::from(b[i][k]));
            let actual = (d[0] * e[1] - d[1] * e[0]) / length;
            let error = (d[0].abs() + d[1].abs() + width) * f64::EPSILON * 32.;
            if (actual - width).abs() + error > width * 1e-5 {
                return Err(unsupported(
                    "panel_seat represented support/gasket residual width audit failed",
                ));
            }
        }
        Ok(())
    };
    audit_band(&outline, &cover_outline, f64::from(p.gap))?;
    audit_band(
        &cover_outline,
        &aperture,
        f64::from(p.lip_width) - f64::from(p.gap),
    )?;
    let tolerance = f64::from(
        dimensions
            .into_iter()
            .chain(p.gasket.iter().flat_map(|g| [g.width, g.thickness]))
            .fold(f32::INFINITY, f32::min),
    ) * 1e-5;
    let mut b = Builder {
        mesh: source.clone(),
        source,
        parent: face,
        provenance: source
            .faces
            .keys()
            .filter(|&&f| f != face)
            .map(|&f| (f, vec![f]))
            .collect(),
        generated: BTreeSet::new(),
        tolerance,
        descendants: BTreeMap::new(),
    };
    b.mesh.faces.remove(&face);
    b.mesh.game_attributes.uv1.remove(&face);
    b.mesh.game_attributes.colors.remove(&face);
    let depth = f64::from(p.recess_depth);
    let bottom = -depth - f64::from(p.seat_thickness);
    let rings = [
        b.ring(&outer, 0.)?,
        b.ring(&outer, bottom)?,
        b.ring(&aperture, bottom)?,
        b.ring(&aperture, -depth)?,
        b.ring(&outline, -depth)?,
        b.ring(&outline, 0.)?,
    ];
    let mut seat = vec![];
    let mut lip = vec![];
    for i in 0..rings.len() {
        let faces = b.strip(&rings[i], &rings[(i + 1) % rings.len()], p.material)?;
        if i == 3 {
            lip = faces.clone();
        }
        seat.extend(faces);
    }
    let cb = -depth + f64::from(gasket_height) + f64::from(p.part_spacing);
    let top = b.ring(&cover_outline, cb + f64::from(p.cover_thickness))?;
    let base = b.ring(&cover_outline, cb)?;
    let top_recess = depth - f64::from(gasket_height) - f64::from(p.cover_thickness);
    let represented_top = f64::from(b.mesh.vertices[&top[0]][2]) - f64::from(p.part_spacing);
    let top_tolerance = if top_recess == 0. {
        tolerance
    } else {
        top_recess * 1e-5
    };
    if represented_top > 0. || (represented_top + top_recess).abs() > top_tolerance {
        return Err(unsupported(
            "panel_seat represented cover top recess audit failed",
        ));
    }
    let mut cover = b.strip(&top, &base, sf.material)?;
    let corners = (0..outline.len()).collect::<Vec<_>>();
    cover.push(b.face(top, corners.clone(), vec![], sf.material, true)?);
    cover.push(b.face(
        base.into_iter().rev().collect(),
        corners.into_iter().rev().collect(),
        vec![],
        sf.material,
        true,
    )?);
    let mut gasket = vec![];
    if let Some(g) = &p.gasket {
        let sum = f64::from(p.gap) + f64::from(g.width);
        let width = sum as f32;
        if (f64::from(width) - sum).abs() > tolerance {
            return Err(unsupported("panel_seat gasket width f32 audit failed"));
        }
        let inside = offset(-width)?;
        audit_band(&cover_outline, &inside, f64::from(g.width))?;
        audit_band(&inside, &aperture, f64::from(p.lip_width) - sum)?;
        let z = -depth + 2. * f64::from(p.part_spacing);
        let rings = [
            b.ring(&cover_outline, z + f64::from(g.thickness))?,
            b.ring(&cover_outline, z)?,
            b.ring(&inside, z)?,
            b.ring(&inside, z + f64::from(g.thickness))?,
        ];
        gasket = b.closed_ring(&rings, g.material)?;
    }
    prune(&mut b.mesh);
    rebuild_edges(&mut b.mesh)?;
    for edge in b.mesh.edges.values_mut() {
        if edge.vertices.iter().all(|v| b.generated.contains(v)) {
            edge.seam = true;
            if let Some(crease) = b.descendants.get(&key(edge.vertices)) {
                edge.crease = *crease;
            }
        }
    }
    validate(&b.mesh)?;
    spatial::reject_intersections(&b.mesh)?;
    let mut all = seat.clone();
    all.extend(&cover);
    all.extend(&gasket);
    detail_plan::finish(
        source,
        b.mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("seat".into(), seat),
            ("lip".into(), lip),
            ("cover".into(), cover),
            ("gasket".into(), gasket),
        ]),
        b.provenance,
    )
}
