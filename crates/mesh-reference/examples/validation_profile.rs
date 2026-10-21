//! cargo run --release -p mesh-reference --example validation_profile -- 128 3
fn main() {
    let mut args = std::env::args().skip(1);
    let dimension: u32 = args.next().unwrap_or_else(|| "128".into()).parse().unwrap();
    let trials: usize = args.next().unwrap_or_else(|| "3".into()).parse().unwrap();
    let mesh = mesh_reference::try_grid(dimension, dimension).unwrap();
    println!(
        "vertices={} faces={} diagnostic_phase_boundary_clocks=true",
        mesh.positions.len(),
        mesh.triangles.len()
    );
    for trial in 0..trials {
        let normal = std::time::Instant::now();
        mesh_core::validate_mesh(&mesh).unwrap();
        let normal_ms = normal.elapsed().as_secs_f64() * 1000.0;
        let optimized_start = std::time::Instant::now();
        mesh_core::validate_mesh_with(&mesh, mesh_core::ValidationMode::Optimized).unwrap();
        let optimized_ms = optimized_start.elapsed().as_secs_f64() * 1000.0;
        let (result, profile) = mesh_core::validate_mesh_profiled(&mesh);
        result.unwrap();
        let geometry_start = std::time::Instant::now();
        let degenerate_count = mesh
            .triangles
            .iter()
            .filter(|t| {
                mesh_core::triangle_degenerate(std::hint::black_box(
                    t.map(|v| mesh.positions[v as usize]),
                ))
            })
            .count();
        std::hint::black_box(degenerate_count);
        let geometry_only_sweep_ms = geometry_start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "trial={trial} normal_ms={normal_ms:.6} optimized_full_ms={optimized_ms:.6} profile={profile:?} separate_geometry_only_sweep_ms={geometry_only_sweep_ms:.6} degenerate_count={degenerate_count} geometry_sweep_is_not_disjoint_stage=true"
        );
    }
}
