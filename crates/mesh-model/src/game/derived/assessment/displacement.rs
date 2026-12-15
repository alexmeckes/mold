//! Necessary vertex-cover bound, not placement optimization or sampled fidelity.
use super::*;

const MAX_PAIR_TESTS: usize = 2_000_000;
const SCOPE: &str = "Necessary displacement-cover floor for QEM/quad-aware all-original-vertex clusters and a verified closed connected oriented genus-zero manifold. Sorted-ID axis-separated witness; not optimal packing, surface fidelity or target reachability. No fixed-pin addition; combined with the persistent-pin floor by maximum only.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisplacementPackingMetric {
    AxisSeparation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DisplacementPackingCertificate {
    pub max_error: f32,
    /// Outward conservative enclosure of accepted original-sample displacement.
    pub effective_radius: f64,
    pub metric: DisplacementPackingMetric,
    pub applicable: bool,
    pub unavailable_reasons: Vec<String>,
    pub source_vertices: usize,
    /// Full bounded lossless source IDs; every pair is separated on an axis.
    pub witness_vertices: Vec<VertexId>,
    pub pair_tests: usize,
    pub pair_test_limit: usize,
    /// A completed prefix witness remains valid when work stops early.
    pub work_limited: bool,
    pub necessary_vertex_floor: Option<usize>,
    pub necessary_triangle_floor: Option<usize>,
    pub scope: String,
}

// Each input/candidate is f32, widened exactly. Nonzero coordinate differences
// are >=2^-149, and their squares >=2^-298; even maximal differences squared
// are <2^259. Thus subtraction/square/positive sum have no binary64 underflow
// or overflow. With u=2^-53, (1-u)^-4 encloses the radius accepted by the
// reducer's three subtractions, squared terms and positive sum. An f32 radius
// squared needs <=48 significant bits. The 32*EPSILON inflation is 64u, safely
// greater than this enclosure including multiplication rounding; next_up is
// outward. Zero is exact: no nonzero f32 displacement can round to zero here.
fn effective_radius(radius: f32) -> f64 {
    if radius == 0. {
        0.
    } else {
        (f64::from(radius) * (1. + 32. * f64::EPSILON)).next_up()
    }
}

fn axis_separated(a: [f32; 3], b: [f32; 3], separation: f64) -> bool {
    (0..3).any(|axis| {
        // Correct rounding followed by next_down is a lower bound on the exact
        // gap, including opposite signs and extremely different exponents.
        (f64::from(a[axis]) - f64::from(b[axis])).abs().next_down() > separation
    })
}

fn greedy(
    points: &[(VertexId, [f32; 3])],
    radius: f64,
    limit: usize,
) -> (Vec<VertexId>, usize, bool) {
    let separation = if radius == 0. {
        0.
    } else {
        (2. * radius).next_up()
    };
    let mut witness = Vec::<(VertexId, [f32; 3])>::new();
    let mut pair_tests = 0;
    for &(id, point) in points {
        let mut separated = true;
        for &(_, previous) in &witness {
            if pair_tests == limit {
                return (witness.iter().map(|p| p.0).collect(), pair_tests, true);
            }
            pair_tests += 1;
            if !axis_separated(point, previous, separation) {
                separated = false;
                break;
            }
        }
        if separated {
            witness.push((id, point));
        }
    }
    (witness.iter().map(|p| p.0).collect(), pair_tests, false)
}

pub(super) fn inspect(
    source: &PolyMesh,
    method: LodMethod,
    max_error: f32,
    topology: &LodTopologyAssumptions,
) -> DisplacementPackingCertificate {
    let mut reasons = vec![];
    if !matches!(method, LodMethod::Qem | LodMethod::QuadAware) {
        reasons.push("method lacks the audited all-original-vertex cluster and topology preservation contract".into());
    }
    if !topology.verified() {
        reasons.push("source is not verified nonempty closed connected oriented genus-zero manifold with distinct triangles, one-cycle vertex links and no isolated vertices".into());
    }
    let applicable = reasons.is_empty();
    let radius = effective_radius(max_error);
    let (witness, tests, limited) = if applicable {
        // PolyMesh uses BTreeMap: source IDs define the stable total order.
        let points = source
            .vertices
            .iter()
            .map(|(&id, &p)| (id, p))
            .collect::<Vec<_>>();
        greedy(&points, radius, MAX_PAIR_TESTS)
    } else {
        (vec![], 0, false)
    };
    let vertex_floor = applicable.then_some(witness.len());
    DisplacementPackingCertificate {
        max_error,
        effective_radius: radius,
        metric: DisplacementPackingMetric::AxisSeparation,
        applicable,
        unavailable_reasons: reasons,
        source_vertices: source.vertices.len(),
        witness_vertices: witness,
        pair_tests: tests,
        pair_test_limit: MAX_PAIR_TESTS,
        work_limited: limited,
        necessary_vertex_floor: vertex_floor,
        necessary_triangle_floor: vertex_floor.map(|v| (2 * v).saturating_sub(4)),
        scope: SCOPE.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_packing_strict_threshold_zero_and_extreme_f32_values() {
        let radius = effective_radius(0.5);
        assert!(radius > 0.5);
        let separation = (2. * radius).next_up();
        assert!(!axis_separated([0.; 3], [1., 0., 0.], separation));
        assert!(axis_separated(
            [0.; 3],
            [f32::from_bits(1.0f32.to_bits() + 1), 0., 0.],
            separation
        ));
        assert!(!axis_separated([0.; 3], [0.7, 0.7, 0.], separation)); // Euclidean-only gap is not claimed.
        assert!(!axis_separated([0., -0., 0.], [-0., 0., 0.], 0.));
        assert!(axis_separated([0.; 3], [f32::from_bits(1), 0., 0.], 0.));
        assert!(axis_separated([f32::MAX, 0., 0.], [-f32::MAX, 0., 0.], 1.));
        assert!(effective_radius(f32::MAX).is_finite());
        assert!(effective_radius(f32::from_bits(1)) > f64::from(f32::from_bits(1)));
    }

    #[test]
    fn axis_packing_budget_retains_only_completed_valid_witness() {
        let points = (1..=8)
            .map(|i| (VertexId(i), [i as f32, 0., 0.]))
            .collect::<Vec<_>>();
        let (witness, tests, limited) = greedy(&points, 0., 4);
        assert_eq!(witness, vec![VertexId(1), VertexId(2), VertexId(3)]);
        assert_eq!(tests, 4);
        assert!(limited);
        let (witness, tests, limited) = greedy(&points, 0., 28);
        assert_eq!(witness.len(), 8);
        assert_eq!(tests, 28);
        assert!(!limited);
    }
}
