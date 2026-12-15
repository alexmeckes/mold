# Verification scripts

Run scripts from the workspace root with the pinned toolchain and committed
`Cargo.lock`. The engine API is discovered through `describe_operation` and
`schema`; these scripts are clients and fixture-specific checks, not another API.
Start with the [agent guide](../docs/agent-guide.md) for an edit and
[contributing](../CONTRIBUTING.md) for verification policy.

## Choose a check

| Task | Entry point |
| --- | --- |
| Format, lint, build and run a reference protocol smoke | `python3 scripts/check.py quick` |
| Add CPU tests or full workspace/GPU verification | `python3 scripts/check.py reference` or `gpu`; inspect `--dry-run` first to see the commands |
| Run Python transport, oracle and runner tests | `python3 -m unittest discover -s scripts -p 'test_*.py'` |
| Test [saved indexed edits](../sdk/python/edit-files.md) on the CPU reference executor | `MESH_CLI=target/release/mesh-cli python3 -B -m unittest scripts.test_mesh_edit_info scripts.test_mesh_edit_files scripts.test_mesh_native_io scripts.test_mesh_surface_cli scripts.test_mesh_surface_plan scripts.test_mesh_surface_edit` |
| Compare verification costs or check executor changes on 48 edits | [Verified edit replay](../benchmarks/agent-modeling/edit-verification/README.md) |
| Exercise guarded agent edits | [agent workflow guide](../docs/agent-workflow.md), [runnable client example](../docs/examples/agent-workflow.py), `verify_agent_workflow.py` |
| Compare mesh-processing latency with identical policies | `benchmark_mesh_processing.py --binary NEW --compare OLD --out artifacts/local/fresh-perf`; persistent CPU sessions, exact semantic hashes, alternating timings; complete LOD evidence and source-immutability checks; opt-in `--case qem_chain_2 --case quad_aware_chain_16` |
| Compare ordinary translation/rotation/socket parameter edits | `benchmark_incremental_bindings.py --baseline OLD --candidate NEW --out artifacts/local/fresh-bindings`; [binding reuse scope](../docs/incremental-bindings.md), paired CPU timings and exact source/native checks |
| Compare prototype-pattern count and path-offset edits | `benchmark_incremental_patterns.py --baseline OLD --candidate NEW --out artifacts/local/fresh-patterns --repeats 3`; [prototype-pattern reuse scope](../docs/incremental-patterns.md), retained count/name/preflight checks, selective frame generation and full hierarchy recomposition |
| Compare parameter-driven spacing/count edits | `benchmark_incremental_parameters.py --baseline OLD --candidate NEW --out artifacts/local/fresh-parameters`; derived controls, cold/warm timings, exact sources/native results and subsequent placement/recovery |
| Compare one-module moves with exact unchanged-source checks | `benchmark_incremental_placement.py --baseline OLD --candidate NEW --out artifacts/local/fresh-placement`; cold and warm calls, exact native/results, repeated-edit history checks |
| Compare preview and export latency on identical native inputs | `benchmark_asset_runtime.py --baseline OLD --candidate NEW --out artifacts/local/fresh-runtime`; persistent CPU sessions, alternating timings, full result and GLB/native byte hashes |
| Compare deeper runtime preparation and response construction | `benchmark_deep_runtime.py --baseline OLD --candidate NEW --out artifacts/local/fresh-deep-runtime --repeats 3`; [scope and validation boundaries](../docs/deep-runtime-performance.md), identical native inputs and complete response/native comparisons |
| Repair poor source triangles, then run guarded LOD | `python3 scripts/review_quality_repair.py`; CPU reference, fresh local outputs, original-reference acceptance, [contract](../docs/quality-repair.md) |
| Single Rust repair and LOD pipeline with frozen original reports | `python3 scripts/review_quality_lod_pipeline.py`; CPU reference, fresh local outputs, native roundtrip and exact independent Rust report comparison; no performance measurement |
| Export accepted quality LOD directly to GLB | `PYTHONPATH=sdk/python python3 scripts/review_quality_lod_export.py`; frozen two-asset policies, default external-reference mode without texture packaging, CPU reference, one source import per asset, unchanged source and independent Rust saved-GLB check; fresh local evidence, no performance measurement |
| Export explicit embedded PNG quality LOD | `PYTHONPATH=sdk/python python3 scripts/review_textured_quality_export.py`; built release CLI and `attribute_review_import` example, CPU reference, fresh local evidence, exact embedded PNG fidelity and independent saved-GLB geometry check; [contract](../docs/quality-lod-export.md#explicit-embedded-png-textures), [evidence](../artifacts/embedded-png-export/README.md) |
| Verify saved quality GLB candidate and embedded PNG fidelity | `PYTHONPATH=sdk/python python3 scripts/review_saved_quality_export.py`; CPU reference, actual saved-file byte checks against current source/options/explicit PNG inputs, fresh local evidence; [contract](../docs/quality-lod-export.md#verify-an-existing-quality-glb), [evidence](../artifacts/saved-glb-fidelity/README.md); transport checks: `python3 scripts/test_mesh_quality_export_verify.py` |
| Compare LOD normal and UV fidelity at frozen triangle counts | `python3 scripts/review_lod_fidelity.py`; add `--guard-surface --uv-weight 0.01` for whole-surface guards; built release CLI and `attribute_review_import`, CPU reference, fresh local output, [scope and limits](../docs/lod-fidelity.md) |
| Compare bounded operators against Blender | [comparison guide](../docs/blender-comparison.md), `blender_compare.py` |
| Assess explicit UV policies | `PYTHONPATH=sdk/python python3 scripts/review_uv_quality.py`; CPU reference, fresh local evidence, caller-authored limits; [contract](../docs/uv-quality.md). Transport checks: `python3 scripts/test_mesh_uv_quality.py` |
| Find a modeling workflow and its supported inputs | [feature index](../docs/README.md); follow that feature's driver and retained report |
| Exercise three small asset briefs and inspect composition blockers | `asset_trial_mechanical.py`, `asset_trial_building.py`, `asset_trial_organic.py`; [trial outcomes and limits](../docs/asset-modeling-trials.md); existing binary, fresh output directory, CPU reference only |
| Resize and tilt a patterned vent with selected clearance checks | `verify_asset_patterns.py --out artifacts/local/fresh-pattern-vent`; [contract and scope](../docs/asset-patterns.md) |
| Change a curved rail and reusable post spacing together | `verify_curve_asset_patterns.py --out artifacts/local/fresh-curved-railing`; [contract and scope](../docs/curve-asset-patterns.md); one explicit CPU reference workflow |
| Place three shared hatch groups on a wall and resize their common source | `verify_subassemblies.py --out artifacts/local/fresh-subassemblies`; [groups and hierarchy](../docs/subassemblies.md); explicit CPU reference |
| Resize a closed hatch loop and change clip count/offset together | `verify_closed_asset_patterns.py --out artifacts/local/fresh-closed-hatch`; [contract and scope](../docs/closed-asset-patterns.md); explicit CPU reference |
| Reproject shared fasteners and a socket-mounted bracket after a cover edit | `verify_surface_asset_attachments.py --out artifacts/local/fresh-surface-attachments`; [contract and scope](../docs/surface-asset-attachments.md); explicit CPU reference |
| Resize the door/window module through shared asset controls | `verify_parametric_asset.py --out artifacts/local/fresh-parametric-building`; [contract and scope](../docs/parametric-assets.md); `--gpu` selects actual GPU execution |
| Rebuild the building and creature with independent local parts | `verify_local_parts.py --out artifacts/local/fresh-local-parts`; [API and scope](../docs/local-parts.md); add `--asset organic --gpu` for the representative actual-GPU run |
| Build the cottage/tree/yard environment and compare CPU/Metal | `verify_environment_cottage.py --mode both --out artifacts/local/my-cottage`; [workflow](../docs/environment-cottage.md) |
| Regenerate a coupled building on a slope and inspect placement clearance | `verify_environment_building.py --mode both --out artifacts/local/my-building-controls`; [controls and scope](../docs/environment-building.md) |
| Regenerate a widening sampled canopy and open gutters | `verify_rail_guided_surfaces.py --mode both --out artifacts/local/my-canopy`; [contracts and scope](../docs/rail-guided-surfaces.md) |
| Check connected quad sheets, welded fascia and variable open sections | `verify_connected_surfaces.py --mode both --out artifacts/local/my-connected-canopy`; [ordinary-path limits and precise continuation](../docs/connected-surface-modeling.md) |
| Check the original canopy through precise shelling, placement and decoded export | `verify_precise_surface_solids.py --mode both --out artifacts/local/my-precise-canopy`; [precise surface solids](../docs/precise-surface-solids.md) |
| Check live precise canopy thickness regeneration and recovery | `verify_precise_feature_stack.py --mode both --out artifacts/local/my-precise-feature-stack`; [precise feature stacks](../docs/precise-feature-stack.md) |
| Regenerate planar details and chamfers on the original precise enclosure | `verify_precise_solid_detailing.py --mode both --out artifacts/local/my-precise-solid-details`; [precise solid detailing](../docs/precise-solid-detailing.md) |
| Regenerate rounded slots, recesses, blended bosses and a sampled lip on that same precise enclosure | `verify_precise_rounded_detailing.py --mode both --out artifacts/local/my-precise-rounded-details`; [precise rounded detailing](../docs/precise-rounded-detailing.md) |
| Check authored precise revolutions, hollow sweeps, matched lofts and an open rail in a bent intake assembly | `verify_precise_constructors.py --mode both --out artifacts/local/my-precise-intake`; [contracts and scope](../docs/precise-constructors.md) |
| Check precise trim, separated bisect, convex prismatic cuts and explicit section reuse | `verify_precise_cutting.py --binary target/release/mesh-cli --checkpoint-preflight --case intake --mode reference --out artifacts/local/my-cutting-budget`, then a fresh full `--mode both` run; [contracts and recorded scope](../docs/precise-cutting.md) |
| Check the small precise angled-bracket union | Run the [two-state example](../docs/precise-solid-union.md#small-angled-bracket) once per executor, then `check_precise_solid_union.py REFERENCE_LOG --gpu GPU_LOG`; offline independent volume/topology/attribute checks and exact mesh comparison |
| Check exact precise boundary connections and the original intake joined without changing sources | `verify_precise_connections.py --checkpoint-preflight --case intake --mode reference --out artifacts/local/my-connection-budget`, then full `--mode both`; [contracts and scope](../docs/precise-connections.md) |
| Shape sampled paths and bend a detailed corridor panel | `verify_path_shaping.py --mode both --out artifacts/local/my-path-corridor`; [contracts and scope](../docs/path-shaping.md) |
| Regenerate uneven terrain, conforming foundation/path and rigid tree placement | `verify_environment_hillside.py --mode both --out artifacts/local/my-hillside`; [workflow and scope](../docs/environment-hillside.md) |

`test_*.py` files are unittest checks. `verify_*.py` drivers exercise particular
fixtures, and `probe_*.py` tools can intentionally record rejection. Read the
driver's `--help` and feature guide before running it: flags and acceptance criteria
are not interchangeable across families. Check the recorded report and individual
JSONL responses, not only the process exit status.

Use a fresh directory under ignored `artifacts/local/` for disposable output.
Preserve checked-in `artifacts/` and `benchmarks/`, including script snapshots.
Those snapshots describe past runs; edit the current scripts here. Old backend
results, timing measurements and acceptance failures remain historical evidence.

The incremental drivers retain their historical `cold_*` field names. Current
native loading fully validates and replays before retaining current grouped
preparation, so the first supported edit after load is not necessarily cold.
Undo/redo invalidate preparation; ungrouped assets retain their full path. Keep old
measurements and drivers unchanged when interpreting a new comparison; see the
[deeper runtime guide](../docs/deep-runtime-performance.md).

## Inverse profile chart checks

The opt-in [precise boundary](../docs/precise-modeling.md) has separate construction and quality drivers:
`verify_precise_dimensional_panel.py` attempts the unchanged original panel and
reports its frozen quality gate separately from construction;
`verify_precise_dimensional_control.py` exercises the synthetic nominal blend-2
operation, recovery and parameter regeneration on both CPU and Metal.
`verify_precise_panel_quality.py --candidate PATH` reopens the original candidate
and evaluates the frozen gate after one subdivision pass; it records a second
pass separately. The construction driver accepts `--executor reference|metal|both`;
all three require a fresh `--out` directory. A synthetic pass is not original-panel
acceptance, and an unavailable quality stage stays unexecuted.

For precise local finishing, `prepare_precise_panel_finishing.py` and
`prepare_precise_y_finishing.py` author bounded, count-checked stages;
`verify_precise_junction_finishing.py` checks composition, recovery and the frozen
one-pass gates separately on reference and Metal. `localize_precise_panel_quality.py`
attributes original quality samples to faces, while
`diagnose_precise_y_finishing.py` checks fixed stencil support against an actual
unmodified-source subdivision control. `probe_precise_panel_finishing.py` discards
private candidates and makes no publication or recovery claim. The model-only
`precise_finishing_probe` example isolates planner phases without document replay;
its explicit IDs are diagnostic inputs, not reusable construction dependencies.
See the [finishing evidence](../artifacts/precise-junction-finishing/README.md) for
exact binary scope and unresolved quality results.

For broader reference-guided fitting, `prepare_precise_reconstruction.py` authors
the bounded Y/original domains and independent position/frame controls;
`prepare_precise_influence.py` maps frozen witnesses to diagnostic sample requests.
`verify_precise_reconstruction.py` records read-only influence, fitting, atomic
rejection or publication/recovery, and the unchanged one-pass quality gate when a
candidate exists. The `precise_reconstruction_probe` Rust example isolates CPU
planning on an exact source snapshot; it does not establish document recovery or
GPU execution. See the [reconstruction evidence](../artifacts/reference-guided-reconstruction/README.md)
for exact controls, binary scopes and unfinished acceptance. Use fresh output
directories and preserve authored values when changing transport paths.
`prepare_precise_orientation.py` copies the retained original/Y controls with only
the explicit frame mode changed. `verify_precise_orientation.py` requires declared
work and wall budgets, records conflicts and polled progress, and requests
cooperative cancellation when its wall window expires. Diagnostic completion does
not replace publication/recovery or the frozen quality gates.

The [dimensional junction guide](../docs/dimensional-junction-modeling.md) and
[retained verification](../artifacts/inverse-profile-charts/verification.md)
distinguish these checks. They do not share a single success criterion.

| Script | What it establishes |
| --- | --- |
| `probe_original_dimensional_junction.py` | Attempts the exact original panel. `--normal-offset` opts into the inverse chart. The current coarse f32 placement rejection is recorded atomically; quality is evaluated only after successful construction. |
| `verify_curved_dimensional_control.py` | Tests synthetic publication, recovery and reference/Metal mesh and GLB equality. `--normal-offset --small-motion-control` explicitly selects the limited blend-1024 control. |
| `diagnose_dimensional_normal_chart.py` | Independently solves all 45 frozen mouth samples numerically; this is not a proof excluding other roots. |
| `compare_dimensional_normal_chart.py` | Compares kernel and independent results at all 45 exact source samples and verifies the original band coverage. |
| `audit_dimensional_coarse_targets.py` | Separately measures f32 placement, feature size and triangle orientation from an explicit fixture and ideal target catalog. It does not execute or publish geometry. |

The model's ignored diagnostic tests export mouth coordinates and ideal targets
when explicitly supplied input/output paths. Find their stable entry points in
[`dimensional_profile_junction/tests.rs`](../crates/mesh-model/src/dimensional_profile_junction/tests.rs).
Never bypass a planner guard or substitute the synthetic control for the original
panel's unchanged quality gate when interpreting these reports.

`verify_core_primitive_composition.py --mode both --out FRESH_PATH` checks the frozen
planar, concave, curved and mixed-face edit chains, native/parameter recovery and
exact reference/actual-GPU stage meshes and GLB bytes. The bridge shell rejection
is an explicit negative case. `--baseline` records failures without claiming acceptance.

`verify_seam_bevel_mixed_inset.py --mode both --out FRESH_PATH` checks the unchanged
original attributed-box acceptance and frozen mixed-sheet/shell inset→extrude
continuations, with native recovery and exact CPU/Metal meshes and exports.
The earlier core-composition driver now requires full original-box acceptance by
default; `--expect-protected-seam-rejection` reproduces its historical partial check
only with an older binary.

`verify_rounded_edge_modeling.py --mode both --out FRESH_PATH` checks frozen attributed
partial/complete fillet enclosures followed by inset/extrusion, independent rounded
coordinates and retained charts, parameter/native recovery and exact CPU/Metal
stage meshes/GLB. `--baseline` records older-engine rejections without acceptance.

`verify_planar_offset_modeling.py --mode both --out FRESH_PATH` checks the frozen
concave armor/slot trim and extrusion workflow, independent areas/volumes/boundaries,
join samples, split/disappearance controls, native recovery and exact CPU/Metal
stage meshes/GLB. `--baseline` records unsupported older-engine discovery separately.


The [precise profile-solid verifier](verify_precise_profile_solids.py) runs the
original frozen enclosure inputs through authored f64 constructors and editable
precise stacks. It checks independent canonical dimensions/volume, private
previews, recovery, baseline restoration and exact paired CPU/GPU results. GLB
positions/topology are checked independently; exported volume is a separate
quantization diagnostic. Run `--mode both --out artifacts/local/<fresh-name>`;
`--binary` can pin an immutable executable. See [the feature guide](../docs/precise-profile-solids.md).

The [profile-solid construction verifier](verify_profile_solid_construction.py)
checks frozen drafted, stepped and hollow concave enclosures against independent
section-area integrals, coordinates, fields and recovery. Run with `--mode both`
for actual GPU/reference mesh and GLB equality and a fresh `--out` directory.

## Graded courtyard

[`environment_courtyard.py`](environment_courtyard.py) emits the frozen site-modeling
program and assembly. [`verify_environment_courtyard.py`](verify_environment_courtyard.py)
checks grading, footprint solids, rounded variable-width strips and a shared Y
junction on CPU/Metal, with exact current-state checkpoint recovery.
Use a fresh output directory; see the [workflow guide](../docs/environment-courtyard.md).
`test_environment_courtyard.py` calibrates the independent geometry checks against
missing coverage, wrong height and shifted-outline failures.

### Hillside entrance and excavation

`environment_access.py` authors the frozen native program/assembly.
`verify_environment_access.py --mode both --out artifacts/local/access-new-run`
checks the baseline and changed site using independent surface/dimension/volume
expectations, recovery and exact CPU/Metal exports. `test_environment_access.py`
calibrates its independent checks. See [the workflow guide](../docs/environment-access.md).

## Building shell workflow

`environment_building_shell.py` emits the frozen two-story L-house programs and
assemblies. `verify_building_shell.py --mode both --out artifacts/local/NEW` checks
baseline/changed CPU and actual GPU construction, independent geometry, recovery
and full/cutaway exports. See [workflow contract](../docs/environment-building-shell.md).

## Woodland workflow

`environment_woodland.py` emits deterministic plant programs beside the fixed L-house.
`verify_woodland.py --mode both --out artifacts/local/NEW` runs frozen baseline/changed
geometry, UV, placement, recovery and exact CPU/Metal export comparisons. The independent
`vegetation_*_checks.py` modules validate branch topology/rings, root volume and leaf/frond
disks. See the [workflow contract](../docs/environment-woodland.md).


`environment_plants.py` emits the connected tree/shrub/tuft recipe from
`docs/examples/composable-plants/controls.json`. `verify_composable_plants.py`
freezes inputs, checks independent geometry and document recovery, and compares
explicit CPU and actual GPU construction/exports. Use a fresh `--out` directory
under `artifacts/local/`; optimization remains paused. Independent helpers
`plant_branch_checks.py`, `plant_leaf_checks.py`, `plant_rosette_checks.py` and
`plant_collar_checks.py` have engine-free negative calibrations.


`verify_reusable_curves_profiles.py --mode both --out artifacts/local/<fresh-name>`
checks shared named curve/profile consumers, independent station and volume
expectations, parameter regeneration, native recovery and CPU/actual-GPU equality.
The source and control hashes are frozen before requests; use a fresh output path.
See [the feature guide](../docs/reusable-curves-profiles.md).


`verify_curve_driven_modeling.py --mode both --out artifacts/local/<fresh-name>`
checks an editable curved walkway with derived rail openings, shared-path repeats,
named-section lofts and a closed curb. It freezes controls/source hashes and
retains CPU/actual-GPU geometry, recovery, export and independent oracle evidence.
See [curve-driven modeling](../docs/curve-driven-modeling.md).


`connected_surface_canopy.py` emits the editable quad roof, welded fascia/lip and
variable-section gutter fixture. `verify_connected_surfaces.py` plans independent
geometry, attachment, recovery and CPU/actual-GPU comparisons; use a fresh output
directory. `test_connected_surfaces.py` calibrates the engine-free oracle with
negative controls. The ordinary-f32 finished canopy rejects during shell construction,
before staging; a separate synthetic staged-shell result is not that constructor's
acceptance result. See the [feature guide](../docs/connected-surface-modeling.md)
for the unchanged guards. The explicit precise continuation passes through
`verify_precise_surface_solids.py`; `verify_precise_feature_stack.py` additionally
checks a persistent thickness-only edit cycle. Those passes do not establish
ordinary-f32 shelling or general precise Scalar-program support.

- `python3 scripts/test_mesh_triangle_quality.py` runs the focused triangle repair
  SDK transport checks (no kernel build or GPU required).
- `python3 scripts/review_triangle_quality_repair.py` requires built `mesh-cli`
  and `attribute_review_import` binaries (override with `--binary`/`--importer`).
  It authors a frozen four-vertex, two-triangle planar panel, imports the source
  once, and calls `repair_triangle_quality` once with explicit limits: shape .3,
  angle 10 degrees, edge ratio 4, sampled distance 1e-6 and normal deviation 0.
  It independently reopens the candidate and compares native Rust quality and
  protected-attribute reports exactly, checks frozen positions/identities and
  triangle counts, and records hashes, requests, reports and summary metrics in
  a fresh ignored `artifacts/local/triangle-quality-repair-*` directory. `--out`
  must also name a fresh directory under `artifacts/local`. It neither reduces
  triangle count nor adjusts limits based on results. This is CPU reference
  evidence, with no visual or performance acceptance claim.

- `PYTHONPATH=sdk/python python3 scripts/review_flip_quality_pipeline.py` compares
  disabled versus opt-in flip-first quality LOD on the existing frozen skewed
  panel with unchanged policy and a two-triangle target. Requires the release
  CLI and `attribute_review_import`; Rust decides acceptance. Checks independent
  original-source quality/attributes, native candidate roundtrip, unchanged source
  identity/revision/mesh, and accepted GLB export with an independent saved-file
  Rust check. Requires the owned GLB fidelity gate to pass with two checked
  triangles, six checked corners and zero mismatches, including `tangent`,
  `tangent_space` and `material_properties`, retaining its full report.
  Tangent expectations share the encoder MikkTSpace algorithm; decoded BIN
  comparisons verify serialization fidelity. PBR factors and alpha semantics
  and exact texture URI references/UV sets are checked; texture pixels and
  packaging remain excluded.
  Writes a fresh `artifacts/local/` directory; no performance claims.

Quality LOD export accepts explicit `texture_files` mapping authored URI strings to
local static PNG paths; Python performs transport only. See the
[embedded PNG contract](../docs/quality-lod-export.md#explicit-embedded-png-textures)
for exact limits and fidelity scope. Focused transport check:
`python3 scripts/test_mesh_quality_export.py`.
