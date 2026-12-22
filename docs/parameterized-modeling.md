# Revising procedural meshes

The document now stores a versioned construction program: named scalar parameters,
ordered named operations, and semantic dependencies. Parameter changes regenerate
privately from an immutable base mesh. Only a completely validated result publishes.
Optimization remains paused; this milestone establishes editing behavior.

The enclosure program (`artifacts/program-revision/enclosure-program.json`, archived) builds
a box, insets its top, makes a cavity, bevels the four connected bottom edges, and
assigns floor/bevel materials. Parameters control width, wall thickness, cavity
depth and bevel width. The acceptance report (`artifacts/program-revision/report.json`, archived)
records real Metal execution through JSONL, including invalid thickness and recovery.

## Document commands

These commands run inside the existing `apply` or `prepare` request. Request-ID
deduplication, expected revisions and preview/commit checks apply.

| Command | Behavior |
| --- | --- |
| `define_program` with `program` | Capture the current mesh as the immutable base and evaluate the definition. Requires no active program. |
| `set_parameters` with `values` | Update named values and regenerate all steps against the same base. |
| `replace_program` with `program` | Replace the definition against the same base, including steps, references and parameter declarations. |
| `bake_program` | Remove the definition while retaining the evaluated mesh, attributes and resolved outputs/selections. Undo restores the program. |

```json
{
  "command": "apply",
  "request_id": "wider-deeper-enclosure",
  "expected_revision": 1,
  "commands": [{
    "command": "set_parameters",
    "values": {"width": 5, "depth": 1.4, "wall": 0.35}
  }]
}
```

`inspect` and prepared previews expose the active definition. Read-only queries,
resolution, export and inspection remain available. Ordinary document commands,
including direct geometry/attribute and named-selection changes, reject while a
program is active. Edit the definition or explicitly bake first; no direct edit
is silently overwritten during regeneration. Import explicitly replaces the entire
document under its existing contract.

Defining a program starts fresh selection/output namespaces. An imported mesh can
be its base and edited through semantic queries. The base captures geometry and
attributes, not the preceding document's procedural history.

## Definition and dependencies

`Program` version 1 contains `parameters` and `steps`. Parameters declare finite
`value`, `min`, and `max`; updates must satisfy those bounds. Numeric operation
inputs are literals or affine parameter references:

```json
{"parameter": "depth", "scale": -1, "offset": 0}
```

Scale defaults to 1 and offset to 0. Expressions evaluate in f64, then convert to
f32 for the model. Nonfinite results, overflow and nonzero values that underflow
to zero reject. This is checked conversion, not exact dimension arithmetic or a
constraint solver. The public parameter setter also leaves its definition unchanged
on invalid patches.

Steps have unique names of at most 64 ASCII letters, digits or underscores. Actions
include the primitive constructors, `profile`, `loft`, legacy `boolean`, `body`,
`boolean_body`, `mechanical_feature`, and `edit`.
Parameterized edits include profile offsets/hollow extrusion, open/closed sweep,
bend/taper/twist, connected chamfers/orthogonal fillets, region inset/extrusion with
holes, extrusion/revolve, inset and bevels, transforms,
loop cuts/slides, mirror/arrays, subdivision and attribute changes. Material IDs,
segment/instance counts, UV arrays, seam flags and query descriptions are literals.
The `Action` and `Edit` enums in `mesh-document/src/program.rs` are the exact vocabulary;
not every low-level operation has a program wrapper. See the [feature guides](README.md)
for additional contracts, or send `{"command":"schema"}` for generated input schemas
and the operation catalogue. Mechanical features parameterize dimensions and origin.

A Boolean action takes a primitive-constructor operand, affine matrix/offset and
material. It prepares that operand on the CPU; the selected executor constructs the
published result. Nested Boolean, loft and edit operands are unsupported. This is
separate from the low-level Boolean operation accepting an eligible supplied mesh.
The newer [body/boolean_body actions](composable-solids.md) construct edited named
operands through the configured executor and support repeated cuts on concave sources.

Each edit declares `source`, `entity_kind`, `min_count`, and `max_count`. Counts obey
`1 <= min_count <= max_count <= 100000`. An unambiguous face dependency looks like:

```json
{
  "source": {"kind": "output", "step": "opening", "role": "cap"},
  "entity_kind": "face",
  "min_count": 1,
  "max_count": 1
}
```

Output dependencies name an earlier step. Roles publish under its name, such as
`opening.cap`, `cavity.cap`, `bottom_ring.bevel_faces`, or `body.vertices.created`.
Forward, self and cyclic references reject. Missing, removed, wrong-kind and
out-of-count targets fail at the consuming step; the evaluator never chooses an
arbitrary first match.

Other sources are `query`, `face_edges`, and `face_vertices`. The latter two expand
queried faces into deduplicated edges or vertices. `face_edges` of a downward-normal
query selects the enclosure's bottom ring. Persistent-ID `connected_faces` seed
queries are prohibited in programs. Query descriptions are currently literal;
parameter references are supported only in typed numeric operation inputs.

Programs are bounded to 128 steps and 64 parameters, in addition to the mesh,
spatial-validation, request and checkpoint limits.

## Identity, recovery and persistence

Generated entities receive fresh IDs on each regeneration. Named step/output
meaning is stable; generated numeric IDs are not. Base entities retain identity
where operations preserve them. Previous revision-scoped references become stale.
Full regeneration can change IDs throughout the generated mesh even for a small
parameter change.

Definitions, bases, evaluated meshes and selections are undoable content. Undo/redo
restores snapshots and advances revision; allocator high-water marks never decrease.
Prepared, failed or abandoned generations reserve already planned/exposed IDs.
Failed updates leave published geometry, definition, parameter values, history and
revision unchanged. An old successful request retries without execution or ID burn.

`program_failed` diagnostics report the step, condition, candidate count and up to
64 candidate references. Execution errors retain a nested cause, including exact
intersection diagnostics. Candidate IDs belong to the unpublished generation.
Provenance identifies `program_step`; `$base` records the reset before step execution.
Original commands, not resolved generated IDs, define request identity.

Checkpoints store full definitions and bases. Loading checks geometry and program
structure without GPU execution or history replay. A checksum detects accidental
corruption; it is not authentication or proof that an externally rewritten snapshot
was derived from its program. Genuine program-free legacy checkpoints migrate to
`construction_program_v1`; program data without that capability rejects.

## Connected bevel contract

`bevel_edges` simultaneously chamfers 1–256 unique connected convex edges at uniform
width. Original corners are solved once; two selected edges share a miter, and
three selected edges create an explicit triangle corner patch. This is not a chain
of isolated bevels at modified corners.

Affected vertices need exactly three incident edges/faces and pairwise orthogonal
edge directions. Selected edges need orthogonal adjacent face planes. Direction
tests use normalized tolerance `1e-5`. Concave/boundary/disconnected selections,
protected seam/crease neighborhoods, invalid widths and unsupported valence reject.
Multiple-edge networks require positive finite width below half every incident
edge length. Isolated bevels retain their previous bound on inward neighbor lengths
without imposing it on the selected edge's own length.

Modified faces preserve identity/materials and interpolate corner UVs. New strips
inherit the lower-ID adjacent face's material with unit quad UVs; three-edge corner
patches inherit the lowest-ID incident face's material with unit triangle UVs.
Unaffected edge metadata survives. Roles are `bevel_faces`, `corner_faces`, and
`modified_faces`; downstream steps can assign desired materials. Full topology and
surface-contact validation checks the result.

## Execution and verification

CPU code resolves dependencies, plans topology and performs spatial validation.
The selected executor constructs each step's positions/corners. The default CLI
uses actual wgpu/Metal; reference execution is explicit. Bevel positions use weighted
GPU recipes, not uploaded CPU-computed output positions. Whole-program device
residency and incremental recomputation remain future work. No performance or
scaling claim is made.

The verification record (`artifacts/program-revision/verification.md`, archived) covers the
JSONL exercise, GPU/reference comparisons on cylinder and imported-panel programs,
connected-bevel analytical tests, and adversarial document tests.

```sh
cargo build -p mesh-cli
python3 artifacts/program-revision/driver.py
```

The driver refuses to overwrite an existing report. Archive previous output before
recording another run. Retained commands/responses can be inspected without rerunning.
HTML exports are inspection snapshots; subsequent edits use the JSON API.

## Retained separable height grids

`describe_operation` with `separable_height_grid` describes an ordinary Program-only
constructor. Its action envelope is `{ "kind": "separable_height_grid", "params": ... }`.
The required controls are `x`, `y`, `f`, `g`, `base`, `bottom`,
`coordinate_bound`, `max_rounding_error` and `material`. Every continuous control
accepts a Scalar. Each axis has 2..33 strictly increasing finite stations, with
`f` matching `x` and `g` matching `y`. At station `(i,j)` the absolute upper Z is
computed in authored f64 as `(base + f[i]) + g[j]`, in that order, and must be
strictly above `bottom`.

The constructor lowers to the ordinary `indexed_surface` planner. Bottom then top
vertices use row-major XY order; each cell has one bottom and one top quad and the
outside perimeter has outward vertical quads. Native represented f32 polygon
planarity, precision, nondegeneracy, contact and resource checks still apply.
No rounding or diagonal substitution repairs a rejected recipe. The named face
roles are `<step>.group_top`, `<step>.group_bottom`, and `<step>.group_walls`;
vertex roles are `<step>.vertices.group_top` and `<step>.vertices.group_bottom`.
Parameter edits regenerate these roles and require fresh references.

Native files require `separable_height_grid_v1`, including uses in body/Boolean
operands and retained history or request receipts. Older binaries reject these
files. A separately attached dimension descriptor may also use kind
`separable_height_grid`; the attachment remains bounded, checksum-covered data,
independent of the editable program, with SDK policy validation and revision stamps.

[Plane-capped profiles](plane-capped-profiles.md) retain arbitrary simple concave
XY outlines and up to eight named polygon holes between two affine height planes.
Discover the separate ordinary `plane_capped_profile` Program action for its
winding, precision, named outputs and exact authored-loop contract.
