//! Face-varying transfer helpers. Values are always taken from explicit ancestors.
use super::*;

pub(crate) fn weighted<const N: usize>(values: &[[f32; N]], weights: &[(usize, f32)]) -> [f32; N] {
    if let Some(&(first, _)) = weights.first()
        && weights.iter().all(|&(i, _)| values[i] == values[first])
        && (weights.iter().map(|(_, w)| w).sum::<f32>() - 1.).abs() <= 1e-5
    {
        return values[first];
    }
    std::array::from_fn(|k| weights.iter().map(|&(i, w)| values[i][k] * w).sum())
}

pub(crate) fn corners(
    source: &PolyMesh,
    out: &mut PolyMesh,
    parent: FaceId,
    child: FaceId,
    weights: &[Vec<(usize, f32)>],
) {
    if let Some(values) = source.game_attributes.uv1.get(&parent) {
        out.game_attributes
            .uv1
            .insert(child, weights.iter().map(|w| weighted(values, w)).collect());
    }
    if let Some(values) = source.game_attributes.colors.get(&parent) {
        out.game_attributes
            .colors
            .insert(child, weights.iter().map(|w| weighted(values, w)).collect());
    }
}

/// Bevel patches joining several charts have no unique chart interpolation.
/// Accept only a shared constant channel on those patches; single-parent faces
/// use the actual affine construction stencil, restricted to that parent's chart.
pub(crate) fn bevel(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(), ModelError> {
    bevel_with_policy(
        source,
        out,
        recipes,
        provenance,
        BevelAttributePolicy::Legacy,
    )
}

/// Seam-domain network patches own their UV1 chart. Their colors use a
/// deterministic source chart at each corner: the lowest-ID incident parent
/// containing the complete affine position stencil. No chart averaging occurs.
/// Retained faces use their own source charts exactly as in legacy bevels.
pub(crate) fn seam_bevel(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(), ModelError> {
    let mut attrs = game::Attributes::default();
    for (&id, face) in &out.faces {
        let parents = provenance.get(&id).cloned().unwrap_or_else(|| vec![id]);
        if parents.len() == 1 {
            transfer_channel(
                source,
                &source.game_attributes.uv1,
                &mut attrs.uv1,
                id,
                face,
                &parents,
                recipes,
            )?;
            transfer_channel(
                source,
                &source.game_attributes.colors,
                &mut attrs.colors,
                id,
                face,
                &parents,
                recipes,
            )?;
            continue;
        }
        let uv1_count = parents
            .iter()
            .filter(|p| source.game_attributes.uv1.contains_key(p))
            .count();
        let color_count = parents
            .iter()
            .filter(|p| source.game_attributes.colors.contains_key(p))
            .count();
        if (uv1_count != 0 && uv1_count != parents.len())
            || (color_count != 0 && color_count != parents.len())
        {
            return Err(unsupported(
                "seam bevel requires all-or-none UV1/colors on generated patch parents",
            ));
        }
        if uv1_count != 0 {
            attrs.uv1.insert(id, face.corner_uvs.clone());
        }
        if color_count != 0 {
            let mut samples = Vec::with_capacity(face.vertices.len());
            for v in &face.vertices {
                let recipe = recipes
                    .get(v)
                    .ok_or_else(|| unsupported("missing seam bevel color stencil"))?;
                if recipe.terms.is_empty()
                    || recipe
                        .terms
                        .iter()
                        .any(|t| !t.weight.is_finite() || t.weight < 0.)
                    || (recipe.terms.iter().map(|t| t.weight).sum::<f32>() - 1.).abs() > 1e-5
                {
                    return Err(unsupported(
                        "seam bevel requires finite convex affine color stencils",
                    ));
                }
                let parent = parents
                    .iter()
                    .filter(|&&parent| {
                        recipe
                            .terms
                            .iter()
                            .filter(|t| t.weight != 0.)
                            .all(|t| source.faces[&parent].vertices.contains(&t.source))
                    })
                    .min()
                    .ok_or_else(|| {
                        unsupported("seam bevel color stencil leaves every incident source chart")
                    })?;
                let sf = &source.faces[parent];
                let weights = recipe
                    .terms
                    .iter()
                    .filter(|t| t.weight != 0.)
                    .map(|t| {
                        (
                            sf.vertices.iter().position(|&v| v == t.source).unwrap(),
                            t.weight,
                        )
                    })
                    .collect::<Vec<_>>();
                samples.push(weighted(&source.game_attributes.colors[parent], &weights));
            }
            attrs.colors.insert(id, samples);
        }
    }
    out.game_attributes = attrs;
    Ok(())
}

/// New charts are an explicit opt-in; retained faces always use their own stencils.
pub(crate) fn bevel_with_policy(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
    policy: BevelAttributePolicy,
) -> Result<(), ModelError> {
    let mut attrs = game::Attributes::default();
    for (&id, f) in &out.faces {
        let parents = provenance.get(&id).cloned().unwrap_or_else(|| vec![id]);
        if !policy.is_legacy() && parents.len() > 1 {
            // A generated strip owns a new UV1 chart, never an average of its
            // unrelated source charts. Missing channels must agree on both sides.
            let uv1 = parents
                .iter()
                .filter(|p| source.game_attributes.uv1.contains_key(p))
                .count();
            let colors = parents
                .iter()
                .filter(|p| source.game_attributes.colors.contains_key(p))
                .count();
            if (uv1 != 0 && uv1 != parents.len()) || (colors != 0 && colors != parents.len()) {
                return Err(unsupported(
                    "generated bevel charts require all-or-none UV1/colors on both incident side faces",
                ));
            }
            if uv1 != 0 {
                attrs.uv1.insert(id, f.corner_uvs.clone());
            }
            if colors != 0 {
                let parent = *parents.iter().min().unwrap();
                let sf = &source.faces[&parent];
                let values = &source.game_attributes.colors[&parent];
                let samples =
                    f.vertices
                        .iter()
                        .map(|v| {
                            // The profile builder's first term names the original edge
                            // endpoint at this ring. Repeat that endpoint's color across
                            // the profile; interpolation along the strip is linear RGBA.
                            let anchor = recipes
                                .get(v)
                                .and_then(|r| r.terms.first())
                                .map(|t| t.source)
                                .ok_or_else(|| {
                                    unsupported("missing generated bevel endpoint ancestor")
                                })?;
                            let i = sf.vertices.iter().position(|&v| v == anchor).ok_or_else(
                                || {
                                    unsupported(
                                        "generated bevel color ancestor leaves chosen side chart",
                                    )
                                },
                            )?;
                            Ok(values[i])
                        })
                        .collect::<Result<Vec<_>, ModelError>>()?;
                attrs.colors.insert(id, samples);
            }
            continue;
        }
        transfer_channel(
            source,
            &source.game_attributes.uv1,
            &mut attrs.uv1,
            id,
            f,
            &parents,
            recipes,
        )?;
        transfer_channel(
            source,
            &source.game_attributes.colors,
            &mut attrs.colors,
            id,
            f,
            &parents,
            recipes,
        )?;
    }
    out.game_attributes = attrs;
    Ok(())
}
fn transfer_channel<const N: usize>(
    source: &PolyMesh,
    input: &BTreeMap<FaceId, Vec<[f32; N]>>,
    output: &mut BTreeMap<FaceId, Vec<[f32; N]>>,
    id: FaceId,
    f: &PolyFace,
    parents: &[FaceId],
    recipes: &BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    if parents.iter().all(|p| !input.contains_key(p)) {
        return Ok(());
    }
    if parents.len() != 1 {
        let value = parents.iter().find_map(|p| input.get(p)).unwrap()[0];
        if parents
            .iter()
            .any(|p| input.get(p).is_none_or(|v| v.iter().any(|x| *x != value)))
        {
            return Err(unsupported(
                "bevel junction requires matching constant UV1/color channels on every incident chart",
            ));
        }
        output.insert(id, vec![value; f.vertices.len()]);
        return Ok(());
    }
    let p = parents[0];
    let sf = &source.faces[&p];
    let Some(values) = input.get(&p) else {
        return Ok(());
    };
    let mut result = vec![];
    for v in &f.vertices {
        let weights = if let Some(i) = sf.vertices.iter().position(|x| x == v) {
            vec![(i, 1.)]
        } else {
            let r = recipes
                .get(v)
                .ok_or_else(|| unsupported("missing bevel corner stencil"))?;
            r.terms
                .iter()
                .filter(|t| t.weight != 0.)
                .map(|t| {
                    sf.vertices
                        .iter()
                        .position(|x| *x == t.source)
                        .map(|i| (i, t.weight))
                        .ok_or_else(|| {
                            unsupported("bevel corner stencil crosses its source attribute chart")
                        })
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        if weights.is_empty()
            || weights.iter().any(|(_, w)| !w.is_finite() || *w < 0.)
            || (weights.iter().map(|(_, w)| w).sum::<f32>() - 1.).abs() > 1e-5
        {
            return Err(unsupported(
                "bevel requires a finite convex affine corner stencil summing to one",
            ));
        }
        result.push(weighted(values, &weights));
    }
    output.insert(id, result);
    Ok(())
}

/// Exact Boolean clipping preserves constant channels on each originating face.
/// Nonconstant channels are rejected before publication until rational corner
/// stencils are part of the BSP representation.
pub(crate) fn boolean_face(
    source: &PolyMesh,
    out: &mut PolyMesh,
    parent: FaceId,
    child: FaceId,
) -> Result<(), ModelError> {
    fn channel<const N: usize>(
        input: &BTreeMap<FaceId, Vec<[f32; N]>>,
        output: &mut BTreeMap<FaceId, Vec<[f32; N]>>,
        parent: FaceId,
        child: FaceId,
        n: usize,
    ) -> Result<(), ModelError> {
        if let Some(v) = input.get(&parent) {
            if v.iter().any(|x| *x != v[0]) {
                return Err(unsupported(
                    "Boolean UV1/color transfer currently requires a constant channel per originating face",
                ));
            }
            output.insert(child, vec![v[0]; n]);
        }
        Ok(())
    }
    let n = out.faces[&child].vertices.len();
    channel(
        &source.game_attributes.uv1,
        &mut out.game_attributes.uv1,
        parent,
        child,
        n,
    )?;
    channel(
        &source.game_attributes.colors,
        &mut out.game_attributes.colors,
        parent,
        child,
        n,
    )
}

/// Preserve surviving source edge policies and explicitly separate each fresh
/// bevel chart from retained side/cap charts. Internal strips share one chart.
pub(crate) fn bevel_edge_policies(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    generated: &[FaceId],
) {
    let support = |v: VertexId| -> BTreeSet<VertexId> {
        recipes
            .get(&v)
            .map(|r| {
                r.terms
                    .iter()
                    .filter(|t| t.weight != 0.)
                    .map(|t| t.source)
                    .collect()
            })
            .unwrap_or_else(|| BTreeSet::from([v]))
    };
    let old = source
        .edges
        .values()
        .filter(|e| e.seam || e.crease != 0.)
        .map(|e| (BTreeSet::from(e.vertices), e.seam, e.crease))
        .collect::<Vec<_>>();
    let generated = generated.iter().copied().collect::<BTreeSet<_>>();
    let mut boundaries = BTreeMap::<[VertexId; 2], (bool, bool)>::new();
    for (&id, face) in &out.faces {
        for (i, j) in face.boundary_corner_pairs().expect("validated bevel face") {
            let e = boundaries
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default();
            if generated.contains(&id) {
                e.0 = true;
            } else {
                e.1 = true;
            }
        }
    }
    for edge in out.edges.values_mut() {
        let a = support(edge.vertices[0]);
        let b = support(edge.vertices[1]);
        for (pair, seam, crease) in &old {
            if a.is_subset(pair) && b.is_subset(pair) {
                edge.seam |= seam;
                edge.crease = edge.crease.max(*crease);
            }
        }
        if boundaries.get(&key(edge.vertices)) == Some(&(true, true)) {
            edge.seam = true;
        }
    }
}
