# Live Blind Novel-Brief Trial Report — Mold (`target/release/mold mcp --reference`)

- **Binary:** `target/release/mold`
- **Pass Rate:** **20/20 (100.0%)**
- **Total Wall-Clock (20 isolated MCP sessions):** **24717.2 ms** (24.72 s)
- **Total MCP Tool Calls:** **295**
- **Runner Script LOC (non-empty, non-comment):** **1351**

| Brief | Status | Wall-Clock (ms) | MCP Calls | Tris | Extents (m) | Key Checks / Failures |
| --- | --- | ---: | ---: | ---: | --- | --- |
| `b01_stepped_mounting_flange` | **PASS** | 3162.8 | 8 | 994 | `[0.239, 0.06, 0.24]` | 7 checks PASS |
| `b02_curved_cable_bracket` | **PASS** | 538.0 | 6 | 296 | `[0.18, 0.1, 0.14]` | 7 checks PASS |
| `b03_dungeon_archway_module` | **PASS** | 717.5 | 10 | 112 | `[3.0, 3.2, 0.8]` | 13 checks PASS |
| `b04_articulated_lantern_prop` | **PASS** | 1784.1 | 18 | 420 | `[0.24, 0.42, 0.24]` | 10 checks PASS |
| `b05_sculpted_relic_totem` | **PASS** | 552.1 | 12 | 794 | `[0.48, 1.38, 0.48]` | 12 checks PASS |
| `b06_biped_automaton_rig` | **PASS** | 1047.0 | 11 | 1236 | `[0.8, 1.8, 0.44]` | 11 checks PASS |
| `b07_armored_paladin_character` | **PASS** | 1445.6 | 13 | 1882 | `[0.96, 1.89, 0.52]` | 15 checks PASS |
| `b08_modular_trim_wall_corner` | **PASS** | 764.2 | 7 | 316 | `[3.04, 3.0, 3.04]` | 13 checks PASS |
| `b09_runed_broadsword_weapon` | **PASS** | 431.2 | 8 | 312 | `[0.28, 1.15, 0.056]` | 10 checks PASS |
| `b10_kite_shield_heraldic` | **PASS** | 486.0 | 11 | 1114 | `[0.632, 1.041, 0.159]` | 9 checks PASS |
| `b11_stylized_dungeon_brazier` | **PASS** | 1332.5 | 20 | 732 | `[0.74, 1.101, 0.74]` | 10 checks PASS |
| `b12_ancient_treasure_chest` | **PASS** | 524.7 | 11 | 272 | `[0.9, 0.69, 0.576]` | 10 checks PASS |
| `b13_oak_foliage_cluster` | **PASS** | 828.0 | 19 | 1436 | `[3.533, 4.765, 3.577]` | 8 checks PASS |
| `b14_fern_groundcover_clump` | **PASS** | 506.8 | 9 | 216 | `[0.999, 0.415, 1.014]` | 7 checks PASS |
| `b15_tracked_scout_mech` | **PASS** | 1723.5 | 23 | 624 | `[2.2, 3.1, 1.8]` | 10 checks PASS |
| `b16_hover_cargo_skiff` | **PASS** | 2253.2 | 28 | 576 | `[2.4, 1.2, 4.55]` | 11 checks PASS |
| `b17_stone_well_courtyard_minizone` | **PASS** | 2322.4 | 29 | 674 | `[6.0, 3.2, 6.0]` | 10 checks PASS |
| `b18_dungeon_shrine_alcove_minizone` | **PASS** | 1821.8 | 35 | 588 | `[5.0, 3.6, 4.0]` | 11 checks PASS |
| `b19_ornate_column_capital` | **PASS** | 697.5 | 6 | 476 | `[0.85, 3.4, 0.85]` | 13 checks PASS |
| `b20_rigged_goblin_raider` | **PASS** | 1778.2 | 11 | 2432 | `[0.72, 1.12, 0.42]` | 13 checks PASS |

## Honest Friction & Findings Log

- **`b01_stepped_mounting_flange`:** Order sensitivity in `boolean_op`: subtracting wider counterbore cylinders *after* concentric narrower through-holes rejected with `degenerate polygon`; cutting counterbores first then drilling through-holes succeeded cleanly.
- **`b01_stepped_mounting_flange`:** `boolean_op(operation='union')` emitted 8 sub-micron (`3.7e-9`..`4.7e-8 m`) micro-sliver triangles along the flange cap retriangulation (exact float32 topology remains 100% manifold: 1491/1491 edges shared by 2 triangles, 0 boundary, 0 non-manifold).
- **`b03_dungeon_archway_module`:** KERNEL BUG (worked around via `sketch_extrude`): Boolean-cut archway (`box` minus `box + cylinder`) + normal map fails `export_mesh` with `MikkTSpace produced an unsupported nonunit or nonorthogonal tangent frame` across `lscm`, `smart`, and `box+pack_only` UVs (even without `bevel_edges`); authoring the profile via `sketch_extrude` passes cleanly.
- **`b03_dungeon_archway_module`:** `MaterialGraph` serde tag for `Fbm3D`/`Noise3D`/`Voronoi3D` is `fbm3_d`/`noise3_d`/`voronoi3_d` (awkward `snake_case` split on `3D`) rather than `fbm_3d`/`noise_3d`/`voronoi_3d`.
- **`b05_sculpted_relic_totem`:** `export_mesh(action='load_binary')` clears the session's `capture_high_poly` snapshot; passing `high_poly_checkpoint` directly to `bake_pbr_maps` works cleanly.
- **`b06_biped_automaton_rig`:** Coordinate-axis inconsistency: `rig_and_skin(action='export_skinned_glb')` exports verbatim coordinates (no Z-up -> glTF Y-up root transform), whereas `export_mesh(action='export_glb')` and `assemble_parts` convert Z-up -> Y-up.
- **`b06_biped_automaton_rig`:** `voxel_heat` at coarse `voxel_resolution=40, diffusion_iterations=24` diffused `0.091` opposite-hip weight across the solid pelvis (0.0 bleed in separated legs); `voxel_resolution=64, diffusion_iterations=12` eliminates pelvis cross-bleed cleanly (0 vertices).
