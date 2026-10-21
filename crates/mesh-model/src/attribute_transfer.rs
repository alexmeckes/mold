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
    let mut attrs = game::Attributes::default();
    for (&id, f) in &out.faces {
        let parents = provenance.get(&id).cloned().unwrap_or_else(|| vec![id]);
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
