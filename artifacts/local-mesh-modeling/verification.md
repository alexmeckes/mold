# Local modeling primitives and Blender comparison

This milestone adds selective triangle/quad face subdivision, individual-face inset
and normal extrusion, shape/field-preserving dissolve by vertex/edge/face selection,
and bounded surface-space knife paths. Seven operation variants are exposed through
Rust model operations, named document selections, scalar-parameter programs and JSONL
discovery. `local_mesh_modeling_v1` guards current content, undo history and retained
requests independently for every variant. Optimization is paused.

## Reproduce

Use the pinned toolchain and lockfile from the repository root. Choose **fresh** output
paths under ignored `artifacts/local/`; retained evidence is never overwritten.

```sh
python3 scripts/check.py gpu --out artifacts/local/my-local-modeling-check
/tmp/geometry-schema-venv/bin/python artifacts/local-mesh-modeling/verify.py --out artifacts/local/my-local-modeling-workflow
python3 scripts/blender_compare.py --out artifacts/local/my-blender-comparison
```

The workflow driver requires Python `jsonschema` (the example names the verification
venv used here). The comparison driver needs the release CLI and an installed Blender;
use `--binary` and `--blender` for other paths. It runs a separate background Blender
with factory startup and never touches an interactive scene. All GPU checks require
an actual adapter and fail without one; they do not fall back to reference execution.

## Evidence

The root verification run passed **791 workspace tests, zero failures
and one existing ignored manual diagnostic**, across 217 test groups. Formatting, strict
Clippy, all 15 Python tests, reference smoke and actual Metal smoke also passed.

- [Full check](full-check/summary.json): formatting, Python runner/comparator tests,
  strict workspace Clippy, release build, complete workspace tests, reference and
  actual GPU protocol smoke. `CARGO_PROFILE_RELEASE_LTO=off` is a verification build
  setting; profiles and geometry algorithms are unchanged.
- [Workflow report](verified/report.json): 20 schemas and 85 operation contracts,
  eight guide sessions (four guides on each executor), native continuation,
  undo/redo, parameter rejection, independent incidence/bounds/volume and exact
  reference/GPU mesh equality. Actual hardware: **Apple M5 Pro / Metal**.
- [Blender report](blender-comparison/summary.json) and
  [comparison guide](../../docs/blender-comparison.md): native BMesh on Blender 5.1.1,
  build `b70da489d7f4`, against identical source geometry and authored fields.
- [GLB validation](verified/mesh.glb.validation.json): zero errors and zero warnings;
  two informational findings. The [GLB](verified/mesh.glb) and
  [HTML snapshot](verified/viewer.html) are derived from the GPU workflow.
- [Protocol archive manifest](verified/protocol-archives.json): lossless gzip logs,
  byte counts, hashes and verified exact decompression. Raw temporary copies remain
  in ignored local output; `.json.gz` files retain every request/response.

The [editable program](program.json) subdivides a box top into four cells, dissolves
the grid into one polygon, cuts two panels, insets them and raises their independent
caps. Both parameter variants have 38 vertices, 67 edges, 31 logical faces, no boundary
edges and Euler characteristic 2. Default signed volume is **9.3125**. Changing cut
position, height and cap scale gives **10.0234375**, within floating-point tolerance.
These values come from the original box volume plus the analytic sum of two frusta;
the driver also independently integrates oriented polygon fans.

The Python runner/comparator suite passes **15 tests**, including eight adversarial
comparison checks. The [documentation audit](docs-final-check.json) checks local
file and heading links; all four feature examples execute on both backends.

## Review outcomes and scope

Inset cap corners sample the original triangulated UV/color fields at their new
positions; extruded caps transport their source samples. New rim/wall UV charts and
seams are explicit. Subdivision uses bilinear quad fields and barycentric triangle
fields, with corner-sample guarantees for conformed neighbors. It does not promise
unchanged non-affine interior fields after retriangulation.

Dissolve and knife reject affected non-affine fields when changed triangulation could
lose an interior UV/color bend. Regression tests cover the boundary-linear but
interior-non-affine case. Additional checks cover seams/creases, per-owner channels,
holes, concave paths, folded surfaces with explicit edge crossings, resource/precision
bounds, collision rejection and transaction recovery.

The comparator has regression tests that reject moved vertices, reversed winding,
wrong UV/materials, unintended creases and missing required seams. The eight accepted
Blender fixtures check geometry and oriented polygon topology; six also match every
checked field/policy, while two deliberately differ in generated unit UV charts and
seams. Three more cases demonstrate explicit support differences. These are bounded
comparisons, not overall Blender parity, interactive Knife parity, MCP/agent-success
measurements or performance evidence. CPU topology planning and publication validation
remain part of the GPU modeling path.
