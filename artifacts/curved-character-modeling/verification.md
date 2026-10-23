# Curved character modeling verification

Three GPT-6.1 Sol agents implemented the primitives in isolated branches. The
orchestrator integrated and reviewed the changes, reconciled native capability
prefixes, and executed the combined workflow and checks. Optimization stayed paused.

## Implemented contracts

- `extrude_curved_region` retains a nonplanar quad disk's cap connectivity and
  corner attributes, adding segmented walls through an explicit scale/twist frame.
- `quad_region_inset` repeats a multi-quad cap graph within authored spatial rings,
  retaining the outside boundary and sampling coherent source fields at guides.
- `fit_loop_curve` retains topology and fields while fitting a closed polyline
  with explicit geometric landmarks, pins and per-landmark-span arc spacing.

All three have direct Rust, selection, scalar-program, JSONL discovery and native
recovery interfaces. Read the [feature plan](../../docs/curved-character-modeling-plan.md)
for links to the full bounds and field policies.

Review tightened extrusion conditioning for distant pivots and small interior cap
edges. Cross-review also found that global arclength prefixes could corrupt a short
span after a long unsampled excursion. Per-span charts and a local arithmetic-error
audit fix that case, with regressions for both the valid unsampled excursion and an
ill-conditioned sampled excursion. No geometry or intersection guard was relaxed.
The full suite also caught an overly broad ear selection in a new test: a normal
query included freshly extruded nose walls. The fixture now combines direction
with spatial bounds. The head driver already uses separate count-checked regions.

## Closed-head acceptance

The [workflow summary](workflow-summary.json) records the orchestrator's independent
reference and actual Apple M5 Pro / Metal runs. Both use frozen executable SHA-256
`3be163bab17f2f14f0046bf5e223d6c7dd57b1da9baf1677993e2eaca4ce21d3`.
The [source manifest](source-manifest.json) records 484 crate, lockfile, toolchain and
driver inputs. GPU recipe construction remains accompanied by CPU topology planning
and publication validation; this is not a fully resident GPU document test.

Each eye, mouth, nose and ear starts from a count-checked two-quad region on a
rounded 96-quad head. Two wall segments attach the nose and ears; two authored inset
rings and fitted six-vertex contours shape capped eye/mouth recesses. The resulting
168-quad cage reloads exactly from native state, then accepts an existing masked jaw
transform. It remains one closed oriented component with Euler characteristic two
at every checked stage.

Two smooth Catmull–Clark levels produce **672 then 2,688 quads**. All faces are
smooth-shaded and all crease values are zero. Independent retained-vertex stencil
error is at most **5.41e-8**. Independent cap transform error is at most **3.69e-8**;
fitted contour target error is at most **2.74e-8**, with exact pinned positions.
The jaw transformation is a position edit, not a new rig or volume-preserving solve.

All **14 mesh snapshot pairs are exactly equal**, and all **four GLB pairs are
byte-identical**. Khronos glTF Validator 2.0.0-dev.3.10 reports **zero errors and
zero warnings for all eight exports**; see [validator results](glb-validation.jsonl).
Two informational notices per export describe tangents without a normal texture
and unused texture coordinates, not geometry failures. Detailed reports accompany each GLB.

The [Metal viewer](gpu/feature-head-smooth-level-2.html),
[front capture](gpu/review-front.png) and
[three-quarter capture](gpu/review-three-quarter.png) show the actual exported
surface. This is an authored modeling acceptance head, not finished character art.
The [editable cage](gpu/feature-head-cage.native.json.gz) is gzip-compressed for
repository storage; decompress it into a fresh local directory before native load.
Snapshots and protocols are also compressed. Uncompressed content hashes remain
in each executor's evidence file.

## API and documentation checks

The [schema audit](schema-report.json) passes all **33 schemas, 142 operation
contracts and 340 documented request shapes**. It also checks 1,007 local links.
The [runnable-example report](examples-report.json) separately records executing
all 14 requests across the three new examples on each executor, with exact final
mesh equality in all three comparisons. Schema validation alone is not execution.

## Complete workspace regression

The orchestrator's [final workspace run](checks/summary.json) passes **1,271 Rust
tests, zero failures and one existing ignored manual Metal diagnostic**, plus
formatting, strict workspace Clippy, 24 Python runner tests and explicit-reference
and actual-Metal smoke. The smoke meshes match exactly. The
[test totals](test-summary.json) summarize the complete log. All 14 new model tests,
six new document tests and three native capability tests pass in this run.

The checked executable hash matches the head, example and schema runs. All 484
source-manifest entries were rechecked after the final run, including the corrected
test fixture. Earlier failed review attempts remain in ignored local output;
the retained workspace report is the complete passing rerun. No GPU check was
substituted with CPU execution.

## Reproduce

Use the pinned toolchain and Cargo.lock from the workspace root. Outputs must be
fresh; do not rerun over this retained evidence:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_curved_character.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/curved-head-new
python3 scripts/check.py gpu --out artifacts/local/curved-check-new
```

No optimization, timing, general GPU scaling or new Blender parity claim is made.
