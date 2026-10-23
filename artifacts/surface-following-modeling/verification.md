# Surface-following modeling verification

Three GPT-6.1 Sol agents implemented the operations; the orchestrator integrated,
reviewed and tested them. Optimization stayed paused.

## Implemented contracts

- [Normal region extrusion](../../docs/extrude-normal-region.md) uses a frozen,
  face-area-weighted source normal field, signed distance, taper and segmented walls.
- [Width-driven curved inset](../../docs/inset-curved-region.md) offsets supporting
  lines in an explicit projection chart, lifts rings onto source triangles and
  redistributes the cap interior. Width is chart distance, not geodesic distance.
- [Boundary-driven patch fitting](../../docs/fit-patch-boundary.md) combines authored
  contour correspondence with the existing bounded ARAP interior solve and exact pins.

All three expose direct Rust, document selections, scalar programs, JSONL discovery,
semantic output roles and native capability guards. Topology, precision, attributes,
resource limits and atomic rejection remain part of each contract. CPU topology
planning and validation accompany actual GPU recipe construction; this is not a
fully resident GPU document or a scaling benchmark.

Review added conditioning audits, corrected the program pin-count limit and clarified
output roles and source budgets. The first workspace run caught an exact no-op
regression: ARAP normalization could move a free vertex at the origin by about
`2.2e-16` despite unchanged constraints. The fix canonicalizes exactly unchanged
constraints to the validated source after the complete solver audits. It does not
snap small motion; a regression preserves an authored `1e-7` displacement. The Sol
agent's 28 focused reference tests passed before the orchestrator's final rerun.
The [earlier failure](review-regression-failure/summary.json) is retained separately.

## Head and armor acceptance

The [workflow summary](workflow-summary.json) records independent explicit-reference
and actual **Apple M5 Pro / Metal** executions with frozen binary SHA-256
`a67d6829db7a9a3c289324dffc34119668f0c58f3995028b38a36bfe5f2da756`.
The [source manifest](source-manifest.json) records 567 crate, toolchain, lockfile,
script and example inputs, rechecked after acceptance.

The head starts from 384 quads. Four-face disks each contain an interior vertex;
authored elliptical contours precede narrow eyelid/lip bands. Normal extrusion
forms the nose, recessed eye sockets and a connected capped mouth cavity. A masked
lower-mouth displacement opens the mouth without changing topology or fields.
The cage and two Catmull–Clark levels contain **504 → 2,016 → 8,064 quads**.
The curved armor feature combines width/depth bands, normal extrusion and pinned
boundary fitting, with **128 → 512 → 2,048 quads**.

Every checked stage is one closed component with opposite edge incidence, Euler
characteristic two and positive signed volume. Subdivision retains smooth shading
and zero creases. Independent retained-vertex stencil errors are at most `2.99e-8`
for the head and `5.59e-8` for armor. Independent cap/segment target error is below
`4.23e-8`, ring supporting-line/lift error below `3.13e-8`, and the single-interior
mean-value/lift oracle error below `2.90e-8`. Boundary target error is below `2.58e-8`;
pins and outside positions remain exact. Workflow interior movement/constraints
are checked separately from the focused rigid-transform ARAP oracle tests.

Each new extrusion/inset step checks full live-face UV1/color coverage, exact
untouched fields and constant-color interpolation. Extrusion also checks exact
retained cap fields. All **25 mesh pairs**
are exactly equal and **seven GLB pairs** are byte-identical across executors.
Khronos glTF Validator reports **zero errors and warnings for all 14 GLBs**; see
[validator summaries](glb-validation.jsonl). This validates the exports, not an engine
import or a new Blender-parity claim.

The [head viewer](gpu/head/head-smooth-level-2.html) and
[armor viewer](gpu/armor/armor-smooth-level-2.html) show the actual Metal exports.
The [head front capture](gpu/head/review-front.png),
[three-quarter capture](gpu/head/review-three-quarter.png) and
[armor capture](gpu/armor/review-isometric.png) record the visual review.
These are authored modeling acceptance fixtures, not finished character or armor art.

## Native checkpoint boundary

The driver first builds incrementally for inspection, then independently replays the
same cage commands in one atomic transaction and requires exact mesh equality. The
new document has distinct history; this is **not lossless history compaction**.
Both editable cages save and reload with exact mesh equality. The deformed head
cage is also saved.
Native files, snapshots and protocols are gzip-compressed here; decompress into a
fresh local directory before loading. Evidence files retain uncompressed hashes.

Full snapshot history exceeds the existing **64 MiB** native bound at the final
subdivided head. Final acceptance checks the expected rejection, unchanged revision
and absent output file. The [Sol reference probe](native-bound-probe/summary.json)
also found the same limit after replaying the entire final surface in one transaction;
that exploratory probe used the explicitly recorded earlier binary. Derived levels
are therefore retained as mesh snapshots, HTML and GLB, with editable cage checkpoints.
No persistence bound or geometric guard was relaxed. A deeper tapered cavity folded
its cap during exploration; the accepted cavity uses distance `-0.1`, taper `1` and
three wall segments.

## API and regression checks

The [schema audit](schema-report.json) passes **33 schemas, 145 operation contracts
and 356 documented request shapes**, including local documentation links. The
[example report](examples-report.json) separately records all **16 authored requests
per executor** across the three examples, with exact final meshes in all cases.
Schema validation alone is not execution.

The orchestrator's [final workspace run](checks/summary.json) passes **1,298
Rust tests, zero failures and one existing ignored manual diagnostic**, formatting,
strict workspace Clippy, 24 Python runner tests, explicit-reference smoke and actual
Metal smoke. [Test totals](test-summary.json) summarize the complete test log.
The checked executable hash matches the workflow, example and schema runs. Earlier
failed exploratory/check attempts are not counted as passing final verification.

## Reproduce

Use the pinned toolchain and Cargo.lock from the workspace root. All output paths
must be fresh; never rerun over retained evidence:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_surface_following.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/surface-following-new
python3 artifacts/surface-following-modeling/verify-examples.py \
  --binary target/release/mesh-cli --out artifacts/local/surface-examples-new
python3 scripts/check.py gpu --out artifacts/local/surface-check-new
```
