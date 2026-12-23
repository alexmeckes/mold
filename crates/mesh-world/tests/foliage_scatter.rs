use mesh_model::game::FoliageSpecies;
use mesh_world::{
    FoliageBiomeLayer, FoliageExclusionZone, FoliageScatterSpec, point_in_exclusion_zone,
    scatter_foliage_instances,
};

/// Synthetic terrain with a flat meadow for x <= 10 and a steep cliff wall (> 45 deg) for x > 10,
/// plus a high alpine plateau in y > 14.
fn sample_test_terrain(x: f32, y: f32) -> (f32, [f32; 3]) {
    if x > 10.0 {
        // Steep ~55 deg cliff slope
        let z = (x - 10.0) * 1.45;
        let nx = -1.45f32;
        let nz = 1.0f32;
        let len = (nx * nx + nz * nz).sqrt();
        (z, [nx / len, 0.0, nz / len])
    } else if y > 14.0 {
        // High elevation band z = 18.0
        (18.0, [0.0, 0.0, 1.0])
    } else {
        let z = 0.25 * (x * 0.2).sin() + 0.20 * (y * 0.2).cos();
        (z, [0.0, 0.0, 1.0])
    }
}

#[test]
fn scatter_foliage_respects_exclusions_slopes_elevations_spacing_and_determinism() {
    let exclusions = vec![
        FoliageExclusionZone::Circle {
            center: [0.0, 0.0],
            radius: 3.5,
        },
        FoliageExclusionZone::Rect {
            min_xy: [-12.0, 4.0],
            max_xy: [-6.0, 10.0],
        },
        FoliageExclusionZone::PolylineCorridor {
            points: vec![[-16.0, -8.0], [0.0, -6.0], [10.0, -4.0]],
            half_width: 2.2,
        },
    ];

    let spec = FoliageScatterSpec {
        min_xy: [-16.0, -16.0],
        max_xy: [16.0, 18.0],
        seed: 777,
        layers: vec![
            FoliageBiomeLayer {
                name: "pines".into(),
                species: FoliageSpecies::PineTree,
                min_spacing: 3.2,
                min_elevation: -2.0,
                max_elevation: 10.0,
                max_slope_deg: 28.0,
                scale_range: [0.85, 1.25],
                max_instances: 24,
                seed_offset: 11,
            },
            FoliageBiomeLayer {
                name: "oaks".into(),
                species: FoliageSpecies::GnarledOak,
                min_spacing: 4.0,
                min_elevation: -2.0,
                max_elevation: 10.0,
                max_slope_deg: 25.0,
                scale_range: [0.90, 1.15],
                max_instances: 12,
                seed_offset: 23,
            },
            FoliageBiomeLayer {
                name: "grass".into(),
                species: FoliageSpecies::GrassClump,
                min_spacing: 1.5,
                min_elevation: -2.0,
                max_elevation: 10.0,
                max_slope_deg: 35.0,
                scale_range: [0.75, 1.30],
                max_instances: 40,
                seed_offset: 37,
            },
        ],
        exclusion_zones: exclusions.clone(),
    };

    let rep_a = scatter_foliage_instances(&spec, sample_test_terrain).expect("scatter A");
    let rep_b = scatter_foliage_instances(&spec, sample_test_terrain).expect("scatter B");
    assert_eq!(
        rep_a, rep_b,
        "foliage scatter must be bit-exact deterministic"
    );

    assert!(
        rep_a.instances.len() >= 30,
        "expected >= 30 scattered instances across meadow, got {}",
        rep_a.instances.len()
    );
    assert!(
        rep_a.rejected_by_exclusion > 0,
        "expected exclusion rejections"
    );
    assert!(
        rep_a.rejected_by_slope > 0,
        "expected steep cliff slope rejections"
    );
    assert!(
        rep_a.rejected_by_elevation > 0,
        "expected plateau elevation rejections"
    );

    // Verify ZERO instances violate exclusion zones, slope caps, or elevation bounds.
    for inst in &rep_a.instances {
        let xy = [inst.position[0], inst.position[1]];
        for zone in &exclusions {
            assert!(
                !point_in_exclusion_zone(xy, zone),
                "instance {:?} at {:?} violated exclusion zone {:?}",
                inst.name,
                xy,
                zone
            );
        }
        assert!(
            inst.position[2] <= 10.0 && inst.position[2] >= -2.0,
            "instance {:?} elevation {} out of bounds",
            inst.name,
            inst.position[2]
        );
        assert!(
            inst.slope_deg <= 35.0,
            "instance {:?} slope {} exceeded cap",
            inst.name,
            inst.slope_deg
        );
    }

    // Verify pairwise Poisson-disk minimum spacing inside each layer.
    for layer in &spec.layers {
        let layer_insts: Vec<_> = rep_a
            .instances
            .iter()
            .filter(|i| i.layer == layer.name)
            .collect();
        for i in 0..layer_insts.len() {
            for j in (i + 1)..layer_insts.len() {
                let dx = layer_insts[i].position[0] - layer_insts[j].position[0];
                let dy = layer_insts[i].position[1] - layer_insts[j].position[1];
                let dist = (dx * dx + dy * dy).sqrt();
                assert!(
                    dist + 1e-4 >= layer.min_spacing,
                    "layer {:?} spacing violation: {dist:.3} < {}",
                    layer.name,
                    layer.min_spacing
                );
            }
        }
    }
}
