# Anatomy modeling verification

Optimization remains paused. GPT-6.1 Sol agents implemented four bounded modeling
operations; the orchestrator integrated the Rust selection/program APIs, JSONL
inspection and schemas, native guards, documentation and acceptance checks.

- `surface_trace` unfolds explicitly authored triangle corridors and makes actual
  open/closed cuts with optional seams, without one global projection direction.
- `curve_sculpt` supplies variable-width/depth pinch, flatten and clay brushes with
  selected-surface graph propagation, masks, pins and explicit symmetry.
- `arap_deform` implements a uniform-weight local/global vertex-spokes ARAP solve
  with proper rotations, hard affine handles, fixed surroundings and diagnostics.
- `quad_junction` replaces a quad disk with authored connectivity or horizontal/
  vertical pole-quartet templates, retaining its attached boundary and fields.

See the [API guide](../../docs/character-api.md) and individual operation guides
for exact budgets and precision limits. All four expose direct operations, named
selection edits and scalar programs. Route entries and handle groups are separate
count-checked targets, resolved again during regeneration. Native capability
`anatomy_modeling_tools_v1` protects current content, history and abandoned receipts.

Review tightened surface-path continuity: adjacent spans and closed endpoints
must share the same face or a containing topological edge/vertex, within local
feature tolerance. Spatial proximity to another disconnected layer cannot create
a join. Regression coverage includes a nearby parallel layer. The private knife
adapter retains exact f64 face-owned intervals until construction, preserving
ordinary knife behavior and its existing rejection bounds.

Independent expectations cover unfolded path length, folded/nonconvex seams,
field interpolation, brush falloff and symmetry, ARAP rigid-motion equivariance,
a planar energy oracle and coupled harmonic solve, hard constraints, quad Euler
characteristic, area, pole valences, retirement and attached-neighbor retention.
Program tests cover scalar regeneration, stale topology IDs, separately resolved
routes/masks/handles, native continuation, replay, failed edits and undo/redo.

The stylized hand is a connected closed 220-vertex, 218-quad cage with five authored
digits. Its deformation retains 112 palm pins and uses 22 hard tip-handle vertices.
The glove is an open fingerless back sheet matched to the rest-hand dimensions,
with cuff/thumb coverage. A central attached 4-by-4 patch receives and relocates
two valence-three and two valence-five poles. Four curve strokes then shape knuckle
creases, followed by a six-interval closed seam across an actual curved hinge.
The glove is not a closed garment or a collision-fitted animated skin. These are
coarse modeling acceptance fixtures, not finished character art.

An initial small glove panel correctly rejected the existing dimension-relative
knife precision bound. The authored panel was enlarged on a regular knuckle patch;
no precision guard was loosened. Disposable preflights remain under ignored
`artifacts/local/`. The first retained check run stopped on a collapsible-if Clippy
warning in the new CLI resolver; the final run includes the style correction.

Mesh operations use CPU planning/validation and the configured recipe executor.
Trace and solver inspection explicitly report CPU-derived execution. No GPU
speedup, automatic routing, global ARAP optimum, automatic quad remeshing, new
Blender parity, or cross-backend portability claim is made. The pinned toolchain,
Cargo.lock and dependency versions are unchanged; verification uses
`CARGO_PROFILE_RELEASE_LTO=off` without modifying Cargo profiles.

Program/native review exposed a pre-existing JSON f64 parsing problem: authored
`1.0530884041331803` decoded one ULP higher, breaking checkpoint integrity.
Workspace `serde_json` now enables its existing `float_roundtrip` feature. This
adds no dependency and changes no version or lockfile. Unrounded guide controls
remain in the regression test; checksum verification is unchanged. The
`checks-verified` attempt was intentionally interrupted during test compilation
when this mismatch was isolated, before recording final acceptance.

A subsequent formatting-only attempt caught a new test formatted with a different
rustfmt configuration. The root reran workspace formatting using the pinned
toolchain before the final `checks-complete` run. Failed/interrupted attempts are
retained with their original status rather than overwritten.

## Final workflow evidence

The [hand](hand-final/report.json), [glove](glove-final/report.json) and
[surface continuation](surface-final/report.json) pass on explicit CPU reference
and actual Apple M5 Pro/Metal using one frozen release binary. Hand construction
and deformation, glove pole insertion/relocation, folded nonconvex cuts, symmetry
and glove detailing produce exactly matching complete meshes. The six GLB pairs
are byte-identical; all [12 exports](gltf-validation.json) pass Khronos validation
with zero errors and warnings.

The hand ARAP solve converges in 20 iterations, reducing energy from approximately
16.0195 to 1.83746. Its normalized global residual is below 3.85e-16 and its
stationarity residual is below 3.94e-5. Pins remain bit-exact; hard-handle error
against independently evaluated targets is below 1.8e-7. These are correctness
and convergence checks, not runtime performance measurements.

Each glove pole patch retains 16 attached boundary edges and all 50 outside faces
and fields. The whole open sheet retains 91 vertices, 156 edges, 66 quads, Euler
characteristic one and projected area 33. The final detailed sheet has 97 vertices,
134 logical faces and 144 render triangles. Its six seam edges form one closed
cycle across a curved hinge. The separate folded nonconvex fixture has eight
closed seam edges and independent unfolded-length error below 4.03e-9.

[Hand review capture](hand-final/gpu/review.png) and
[glove review capture](surface-final/gpu-glove/review.png) show the actual final
Metal snapshots. Viewers expose coarse topology; the glove crease heights are
small and should not be mistaken for a detailed sculpt. Native checkpoints retain
UV0/UV1/colors/materials and edit state; OBJ files are labeled geometry/UV0 previews.

The [combined audit](workflow-report.json) independently recomputes nine mesh file
pairs (including the glove's duplicate continuation snapshot), six GLB pairs and
one solver report pair. It verifies driver/input/export hashes and actual Metal
adapter evidence. The [schema audit](schema-final/report.json) validates all 31
schemas, 132 operation contracts and 316 example requests.

The full workspace runner records formatting, strict Clippy, Python runner tests,
Rust tests and explicit-reference/actual-Metal smoke in
[checks-complete](checks-complete/summary.json). The
[source manifest](source-manifest.json) records the final changed crate files,
workspace JSON feature, unchanged lock/toolchain hashes and workflow binary hash.

Final full workspace verification passes **1,193 Rust tests, zero failures
and one existing ignored manual diagnostic**, plus 24 Python runner tests,
formatting and strict workspace Clippy. Explicit-reference and actual-Metal
protocol smoke both pass with exact mesh agreement. The workspace smoke and all final workflow drivers use the same binary hash,
recorded in their reports.
