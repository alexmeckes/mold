# Live Blind Novel-Brief Trial Report — Mold (`target/release/mold mcp --reference`)

- **Binary:** `target/release/mold`
- **Pass Rate:** **6/6 (100.0%)**
- **Total Wall-Clock (6 isolated MCP sessions):** **14491.9 ms** (14.49 s)
- **Total MCP Tool Calls:** **65**
- **Runner Script LOC (non-empty, non-comment):** **524**

| Brief | Status | Wall-Clock (ms) | MCP Calls | Tris | Extents (m) | Key Checks / Failures |
| --- | --- | ---: | ---: | ---: | --- | --- |
| `b01_stepped_mounting_flange` | **PASS** | 8586.3 | 8 | 994 | `[0.239, 0.06, 0.24]` | 7 checks PASS |
| `b02_curved_cable_bracket` | **PASS** | 643.5 | 6 | 296 | `[0.18, 0.1, 0.14]` | 7 checks PASS |
| `b03_dungeon_archway_module` | **PASS** | 826.8 | 10 | 112 | `[3.0, 3.2, 0.8]` | 13 checks PASS |
| `b04_articulated_lantern_prop` | **PASS** | 2035.5 | 18 | 420 | `[0.24, 0.42, 0.24]` | 10 checks PASS |
| `b05_sculpted_relic_totem` | **PASS** | 790.7 | 12 | 794 | `[0.48, 1.38, 0.48]` | 12 checks PASS |
| `b06_biped_automaton_rig` | **PASS** | 1609.1 | 11 | 1236 | `[0.8, 1.8, 0.44]` | 11 checks PASS |

## Honest Friction & Findings Log

- **`b01_stepped_mounting_flange`:** Order sensitivity in `boolean_op`: subtracting wider counterbore cylinders *after* concentric narrower through-holes rejected with `degenerate polygon`; cutting counterbores first then drilling through-holes succeeded cleanly.
- **`b01_stepped_mounting_flange`:** `boolean_op(operation='union')` emitted 8 sub-micron (`3.7e-9`..`4.7e-8 m`) micro-sliver triangles along the flange cap retriangulation (exact float32 topology remains 100% manifold: 1491/1491 edges shared by 2 triangles, 0 boundary, 0 non-manifold).
- **`b03_dungeon_archway_module`:** KERNEL BUG (worked around via `sketch_extrude`): Boolean-cut archway (`box` minus `box + cylinder`) + normal map fails `export_mesh` with `MikkTSpace produced an unsupported nonunit or nonorthogonal tangent frame` across `lscm`, `smart`, and `box+pack_only` UVs (even without `bevel_edges`); authoring the profile via `sketch_extrude` passes cleanly.
- **`b03_dungeon_archway_module`:** `MaterialGraph` serde tag for `Fbm3D`/`Noise3D`/`Voronoi3D` is `fbm3_d`/`noise3_d`/`voronoi3_d` (awkward `snake_case` split on `3D`) rather than `fbm_3d`/`noise_3d`/`voronoi_3d`.
- **`b05_sculpted_relic_totem`:** `export_mesh(action='load_binary')` clears the session's `capture_high_poly` snapshot; passing `high_poly_checkpoint` directly to `bake_pbr_maps` works cleanly.
- **`b06_biped_automaton_rig`:** Coordinate-axis inconsistency: `rig_and_skin(action='export_skinned_glb')` exports verbatim coordinates (no Z-up -> glTF Y-up root transform), whereas `export_mesh(action='export_glb')` and `assemble_parts` convert Z-up -> Y-up.
- **`b06_biped_automaton_rig`:** `voxel_heat` at coarse `voxel_resolution=40, diffusion_iterations=24` diffused `0.091` opposite-hip weight across the solid pelvis (0.0 bleed in separated legs); `voxel_resolution=64, diffusion_iterations=12` eliminates pelvis cross-bleed cleanly (0 vertices).
