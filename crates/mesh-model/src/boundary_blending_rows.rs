//! Finite physical multi-depth joining strips; compose constrained fairing separately.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row<S = f64> {
    pub start_station: usize,
    pub directions: Vec<[S; 3]>,
    /// Incremental physical distance between successive rows at each station.
    pub spacing: Vec<Vec<S>>,
    /// Retained authored direction weight per additional depth (0..=1).
    pub slope_falloff: S,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub boundary_anchor: [S; 3],
    pub anchor_tolerance: S,
    pub rows: Vec<Row<S>>,
    pub max_displacement: S,
    pub max_distance: S,
    pub max_boundary_angle_radians: S,
    #[serde(default)]
    pub allow_sheet_boundary: bool,
}

/// Preserves incoming boundary, pins, exterior vertices, topology and all fields.
/// Continuations must be complete connected quad strips with no overlapping controls.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if p.rows.is_empty()
        || p.rows.len() > 16
        || p.rows.iter().any(|r| {
            !(2..=32).contains(&r.directions.len())
                || r.spacing.is_empty()
                || r.spacing.len() > 8
                || r.spacing.iter().any(|level| {
                    level.len() != r.directions.len()
                        || level.iter().any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
                })
                || !r.slope_falloff.is_finite()
                || !(0. ..=1.).contains(&r.slope_falloff)
        })
    {
        return Err(invalid(
            "blending rows require 1..16 strips, 2..32 stations, depth 1..8, complete positive spacing and finite slope_falloff in 0..=1",
        ));
    }
    let params = boundary_row_control::Params {
        boundary_anchor: p.boundary_anchor,
        anchor_tolerance: p.anchor_tolerance,
        rows: p
            .rows
            .iter()
            .map(|r| boundary_row_control::Row {
                start_station: r.start_station,
                directions: r.directions.clone(),
                spacing: r.spacing[0].clone(),
            })
            .collect(),
        max_displacement: p.max_displacement,
        max_distance: p.max_distance,
        max_boundary_angle_radians: p.max_boundary_angle_radians,
        allow_sheet_boundary: p.allow_sheet_boundary,
    };
    let depths = p
        .rows
        .iter()
        .map(|r| (r.spacing.clone(), r.slope_falloff))
        .collect::<Vec<_>>();
    boundary_row_control::build_depths(source, faces, pins, &params, &depths)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_authored_values_retain_all_depths() {
        let row = Row {
            start_station: 1,
            directions: vec![[0., 1., 0.], [0., 1., 0.]],
            spacing: vec![vec![0.100000000000003, 0.2], vec![0.300000000000007, 0.4]],
            slope_falloff: 0.500000000000009,
        };
        let mut value = serde_json::to_value(&row).unwrap();
        assert_eq!(serde_json::from_value::<Row>(value.clone()).unwrap(), row);
        value
            .as_object_mut()
            .unwrap()
            .insert("depth".into(), serde_json::json!(2));
        assert!(serde_json::from_value::<Row>(value).is_err());
    }
}
