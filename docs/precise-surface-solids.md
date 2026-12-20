# Precise surface solids

Optimization remains paused. This extension adds explicit area-normal quad
shelling, rigid component placement and local-coordinate GLB export to the
[precise modeling document](precise-modeling.md). Ordinary f32 operations and
their precision guards remain unchanged. This is a bounded modeling path, not
an automatic conversion of existing programs to f64.

## Entry and operations

Build and inspect the source through the ordinary program API, bake the program,
then use `precise_begin`. Entry widens the exact stored binary32 coordinates; it
does not reconstruct lost authoring precision from their JSON decimal spelling.
Named selections and output roles survive entry. Precise commands use the new
document identity and its revision, starting at zero.
The whole imported mesh must satisfy the existing precise triangle/quad contract;
general n-gons and polygons with holes remain unsupported by this document type.

Discover `precise_quad_shell` and `precise_place` with `describe_operation`.
For editable shell/placement parameters and dependent regeneration, use
[precise feature stacks](precise-feature-stack.md). The direct operations below
remain available before a live stack is defined.

Both are selection operations used inside `precise_apply` or `precise_prepare`
through `apply_to_target`. Use count-checked named/output face targets, with
an `output_prefix`. Neither is an ordinary `Operation` or a Scalar program action.

Run the [standalone plane-to-solid example](examples/precise-surface-solids.jsonl):

```sh
target/release/mesh-cli run --reference < docs/examples/precise-surface-solids.jsonl
```

The shell operation has this shape:

```json
{"kind":"precise_quad_shell","params":{"thickness":0.1,"placement":"inward","weights":[]}}
```

It takes one connected, complete open sheet of 1–1024 simple quad faces, with
consistently oriented faces and manifold vertex fans. It retains represented
diagonals when computing area-weighted vertex normals. Placement is `inward`,
`outward` or `centered`. Optional weights identify distinct selected vertices
and multiply the f64 thickness by positive finite f64 weights. IDs are
revision-scoped u64 values; clients must handle them losslessly.

The source is bounded to 4096 faces, 16384 vertices, 32768 edges and 16384
derived triangles. Intermediate output is bounded to 32768 faces/vertices
and 98304 edge incidences. Degenerate, folded, intersecting, disconnected or
poorly conditioned candidates reject before publication. Generated front,
back and rim faces are quads, with material, shading and corner fields transferred
under the shell contract. Inspect the resulting roles rather than predicting IDs.

Rigid placement has this shape:

```json
{"kind":"precise_place","params":{"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[16,0,0]}}
```

The f64 matrix must be a proper orthonormal rotation. Scaling, reflection and
partial vertex-connected components reject. Translation and rotation operate
on logical f64 source coordinates, preserving topology and attributes.

CPU planning produces canonical f64 targets. Both operations construct positions
through the configured compensated f32 GPU recipes, using immutable source
vertex anchors and decoding into logical f64 coordinates. Reference execution
uses the same recipe arithmetic. Publication validates actual decoded positions,
topology, contacts and operation-specific checks; it never substitutes CPU
geometry for a failing GPU result. The existing dimension-relative placement
cap and conditioning bounds are preserved.

Prepare/discard/commit, request replay, undo/redo and precise native recovery
apply. New checkpoints declare `precise_quad_shell_v1` and/or
`precise_rigid_placement_v1` when retained history or requests use them.
Missing, unknown or inconsistent requirements reject. Old precise documents
without these operations retain their earlier serialization.

## Explicit game export

Use `describe_command` with `command_name: "precise_export_glb"` for its request
and report schemas. The request takes `expected_revision`, `path`, a count-checked
face `target`, f64 translation `placement`, positive `max_world_error`, and
ordinary GLB material `options`. The legacy `options.pivot` must be zero.

Export is a read-only CPU conversion. It rebases selected positions to the first
selected vertex by ID and normalizes by the largest axis displacement from that
origin, using a deterministic rule. GLB stores local f32 vertex positions with
JSON translation and uniform scale, plus the model Z-up to glTF Y-up transform.
Materials, UV0/UV1, colors and shading follow the existing owned exporter.
There is no change to the precise source mesh.

The exporter audits the actual binary POSITION streams and serialized node
transforms, validates local and reconstructed topology, and rejects changed
triangulation, collapsed or reversed geometry, contacts, or a world reconstruction
error above the caller's tolerance. Failed conversion does not write the file.

**The tolerance applies to f64 mathematical evaluation of the serialized node
transforms.** A game engine may use f32 transform arithmetic and incur additional
error; the report separately measures an f32 consumer calculation. This export
does not promise arbitrary world-coordinate precision in a game engine. Preserve
local assets and scene transforms when integrating with a target engine.

## Original canopy acceptance

The driver retains the original connected canopy controls, target coordinates
and frozen vertex, area, volume and paired-normal thickness gates:

```sh
python3 scripts/verify_precise_surface_solids.py --mode both --out artifacts/local/my-precise-canopy
```

It removes the ordinary roof shell and roof staging steps from source
construction. Gutter and unrelated component construction/staging operands stay
unchanged, but those independent consumers run before roof construction. This
avoids their transient contact with the unstaged roof; the first attempt with
the original ordering correctly rejected that contact. All retained step objects
and source coordinates remain unchanged.
After program baking and precise entry, it shells the connected roof/fascia/lip
and applies the original staging translation. Exports use the original assembly
placements. Baseline and changed controls run independently through the same
explicit boundary; this is not live Scalar-program regeneration in precise mode.

The independent verifier checks geometry, source isolation, preview/replay,
failure atomicity, undo/redo, checkpoint reopening, and decoded GLB positions and
roof thickness. CPU/Metal agreement supplements those geometric checks. The
original ordinary-f32 failures remain in their retained evidence.

The retained workflow (`artifacts/precise-surface-solids/README.md`, archived) passes both
original parameter sets on CPU reference and actual Apple M5 Pro / Metal, with
exact meshes, IDs and GLB bytes. The original 8e-7 thickness gate passes before
and after export. Recovery, failure atomicity and the old precise native
checkpoint compatibility check pass. The ordinary-f32 shell still rejects.
Final verification covers 2,274 Rust tests across all workspace executables
(six existing manual diagnostics ignored), doc tests, 335 Python tests, strict
Clippy and reference/actual Metal smoke. The retained report explains the
test-only stale chamfer correction and split workspace coverage.
No live precise Scalar-program, visual acceptance, performance or cross-backend
portability claim follows from this extension.
