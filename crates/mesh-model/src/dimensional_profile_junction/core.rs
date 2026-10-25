use super::*;

pub(super) struct Recipe {
    pub faces: Vec<FaceId>,
    pub boundary: Vec<VertexId>,
    pub spokes: usize,
    pub scale: f64,
    pub guides: Vec<[f32; 3]>,
    pub precise: Vec<[f64; 3]>,
    pub topology: quad_junction::QuadJunctionTopology,
}
pub(super) fn replace(
    source: &PolyMesh,
    params: &Params,
    recipe: Recipe,
) -> Result<OperationPlan, ModelError> {
    let Recipe {
        faces: core_faces,
        boundary: core_boundary,
        spokes,
        scale,
        guides,
        precise,
        topology,
    } = recipe;
    if spokes <= 10 {
        let plan = quad_patch_replace::build(
            source,
            &core_faces,
            &quad_patch_replace::QuadPatchReplaceParams {
                boundary_anchor: source.vertices[&core_boundary[0]],
                anchor_tolerance: floor(params.anchor_tolerance.min(scale))?,
                interior_points: guides,
                topology,
                max_distance: floor(params.max_distance)?,
                reference: None,
            },
        )?;
        let targets = plan.vertex_roles["interior"]
            .iter()
            .copied()
            .zip(precise)
            .collect::<BTreeMap<_, _>>();
        boundary_resample::audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
        Ok(plan)
    } else {
        // A single alternating split would retain an unsupported six/eight-way
        // center. Use the existing bounded generated quartet grid instead of
        // admitting a higher-valence pole or weakening replacement validation.
        let half = core_boundary.len() / 2;
        let mut widths = (4..half)
            .filter(|w| half - w >= 3 && w * (half - w) <= 64)
            .collect::<Vec<_>>();
        widths.sort_by_key(|w| w.abs_diff(half - w));
        widths.truncate(9);
        if widths.is_empty() {
            return Err(unsupported(
                "dimensional junction core boundary has no bounded quartet layout",
            ));
        }
        // An explicit nine-layout work budget bounds this template search.
        // Every attempted layout retains all existing precision/contact guards;
        // aspect-ratio order and ascending-width ties make selection repeatable.
        let candidate_count = widths.len();
        debug_assert!(candidate_count <= 9);
        let mut first_error = None;
        for width in widths {
            let height = half - width;
            match generated_pole_patch::build(
                source,
                &core_faces,
                &generated_pole_patch::Params {
                    boundary_anchor: source.vertices[&core_boundary[0]].map(f64::from),
                    anchor_tolerance: params.anchor_tolerance,
                    short_side: width as u32,
                    pole_cell: [(width / 2 - 1) as u32, (height / 2 - 1).max(1) as u32],
                    max_distance: params.max_distance,
                    iterations: params.iterations,
                    tolerance: params.tolerance,
                    reference: None,
                },
            ) {
                Ok(plan) => return Ok(plan),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        Err(context(
            first_error.unwrap(),
            &format!("all {candidate_count} bounded quartet layouts rejected (first candidate)"),
        ))
    }
}
