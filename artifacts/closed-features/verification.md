# Closed features and live component verification

This milestone adds `closed_path_feature`, `edge_flange` and `feature_pattern`
across typed Rust operations, named selection edits, parameterized programs and
JSONL discovery/schema APIs. Live component definitions are readable in document
content and inspection, resolve current connected faces, and work as program
targets and assembly part selections. The append-only `closed_features_v1` native
capability guards current content, history and abandoned request ledgers.
Optimization remains paused. CPU topology planning/validation and GPU recipe
construction remain explicit; no performance or scaling claim is made.

## Power-unit workflow

The [final workflow](verified/attempt04/report.json) builds a hollow wall-mounted
power unit with 200 vertices, 112 logical faces and 432 exported triangles:

- A closed perimeter groove creates an editable central island.
- Five patterned through-vents cut that island and the paired cavity face.
- An underside closed rib preserves all five existing vent holes in its island.
- Two attached edge flanges share topology with the body; four patterned mounting
  holes cut through their paired top/bottom faces.
- `power_body` is defined immediately after the box. Its live membership includes
  every later generated face, supplies a subsequent paint edit and exports the
  complete body without a final snapshot-selection workaround.

Default and resized GPU/reference meshes match exactly. Regeneration changes body
width from 8 to 9, vent spacing from 0.8 to 0.9 and flange reach from 0.75 to 0.9.
A vent-spacing value of 2 fails at the vent step without changing mesh, full
inspection state, revision or history on either executor. Undo/redo, native
reopening and subsequent regeneration pass. Every edge has opposite directed
incidences, the assembly is exactly one connected component, every face has UV1
and color arrays, and authoring intersection checks are empty.

The [independent geometry audit](verified/attempt04/independent-geometry.json)
integrates oriented polygon boundaries and holes independently of the planner.
Expected volumes are 56.6385 and 62.4285; maximum measured error is 2.59e-7.
It also checks loop areas/heights, island vent retention, mounting-hole areas,
corner array lengths and affine top UV1. Maximum checked top-field error is 1.11e-6
under the explicit fixture bound 1.5e-5. Flange faces use fresh metric charts;
their UV1 is checked against UV0, not against the original body's planar field.

## Export and engine checks

The [GLB audit](verified/attempt04/independent-export-audit-current.json) checks
1,296 corner records against source position/material/UV0/UV1/color associations,
source-face triangle ownership, winding, oriented areas, split normals and tangent
frames. Forty-five independent rays through all nine exported openings miss the
mesh, while seven adjacent panel/channel/flange samples hit the expected planes.
This is not an atlas nonoverlap, texel-density or MikkTSpace equivalence
claim. The final paint is uniform; varying-color transfer is covered by model tests.

[Khronos validation](verified/attempt04/power-unit.glb.validation.json) reports zero
errors and zero warnings, with four informational messages.
[Godot 4.7 import](verified/godot01/report.json) verifies one mesh/instance,
432 triangles, bounds/placement, materials, UV0, UV1 and colors. This fixture has no
colliders or animation, and does not claim engine physics-ray validation.

The [viewer](verified/attempt04/power-unit-viewer.html) reads actual GLB buffers and
node transforms. Visual review confirms the perimeter channel, vents, four
mounting holes, attached ears and hollow underside with reinforcement.
[Isometric](verified/attempt04/power-unit.png) and
[underside](verified/attempt04/underside.png) screenshots retain that inspection.
Viewer colors identify material groups; it is not a PBR render.

## Review and regressions

Three Sol 6.1 agents implemented the geometry families, shared API wiring,
contracts and documentation. The root integrated live component selections,
authored the combined fixture, reviewed code and ran the final acceptance checks.
Independent peer review covered other planners, component semantics and audit
scripts. Review fixed two precision issues before the final run:

- Radial patterns reduce represented degrees modulo 360 before trigonometry and
  preserve cardinal rotations. Placement audits include frame translation and
  basis residuals relative to generated feature dimensions, including tiny details.
- Flanges audit actual inward rail displacement from the incident side plane;
  a permissive normal-angle threshold alone could accept a sheared side.

Focused model tests cover analytical volumes/areas, rotated geometry, preserved
holes/channels/edge policies, complete-solid interference/nesting, f32 limits and
middle-instance failure. There are 6 closed-loop, 8 flange and 6 pattern model tests;
3 closed-loop, 2 flange and 3 pattern document tests; 7 component tests; and actual
GPU tests for all three geometry families on Apple M5 Pro / Metal. Other GPU
backends remain unvalidated. Native tests independently exercise each feature's
current/history/abandoned-request capability guard.

A live output seed retired by a generic split/delete rejects atomically; a semantic
query can reselect replacement faces. Seeds spanning disconnected components reject.
A single surviving seed follows its own component after a split. The feature does
not imply persistent whole-solid identity across arbitrary splits or replacement.

## Evidence and bounded scope

Attempt 01 exposed a mounting-hole fixture that exceeded the existing local f32
precision bound; its coordinates/radius were adjusted without relaxing the kernel.
Attempt 02 showed the original six-face seed bound was too small after inset output
descendants expanded to ten. The seed now explicitly permits up to 64 faces;
component membership has a separate bound of 4096. Attempt 03 passed before the final
peer precision guards; attempt04 is the accepted final-binary run.

Closed loops are explicitly sampled planar miter paths with 3..32 samples, not
analytic or rounded joins. Flanges require a straight edge, orthogonal planar
incident side and a strictly interior span. Patterns request 1..32 placements but
retain the existing 16-hole support limit. Features reject interference, ambiguous
geometry, invalid attributes and unrepresentable details instead of repairing or
clipping silently. See the linked feature guides for all bounds.

Retained large JSON files are packaged losslessly by `archive-evidence.py`; originals
remain locally available and a manifest records raw/compressed hashes. Use a fresh
directory for every rerun. Full regression and schema records are linked below.

[Schema/API audit](verified/schema02/report.json) passes 20 schema bundles,
73 operation contracts, 136 focused schemas, 110 recorded requests, 25 documented
examples and 204 local links at that audit revision. Runnable examples execute through the explicit
reference backend; actual GPU behavior is verified separately above.

[Full workspace check](verified/full-check01/summary.json) passes formatting,
seven runner self-tests, strict workspace Clippy, the release build,
704 workspace tests with zero failures and one existing ignored manual diagnostic,
and explicit-reference/actual-GPU smoke with exact mesh comparison.
[Test counts](verified/full-check01/test-counts.json) summarize 192 test groups.
Release verification uses `CARGO_PROFILE_RELEASE_LTO=off` with the pinned toolchain.
