# Integrated planar path grooves and ribs

`path_feature` makes a recessed panel line or raised reinforcement on one existing
ordinary planar face of a closed, oriented solid. The footprint is a constant-width
strip around an explicit open polyline in the face's anchor/tangent frame. Groove
depth runs inward; rib height runs outward. Both modes replace the footprint on the
support face with an integrated wall ring and a floor or cap. They do not leave a
disconnected overlapping strip.

Discover the current direct and selection schemas with
`{"command":"describe_operation","operation":"path_feature"}`. Use the named
selection wrapper below or a count-checked [program target](parameterized-modeling.md).
Direct, selection and parameterized program edits all support this operation.

## Example

Run from the workspace root with explicit reference execution:

```sh
cargo run --release -p mesh-cli -- run --reference <<'JSONL'
{"command":"apply","request_id":"body","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[8,6,4]}},"output_prefix":"body"}]}
{"command":"select_normal","request_id":"top","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.999}
{"command":"apply","request_id":"groove","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$top","operation":{"kind":"path_feature","params":{"anchor":[0,0,2],"tangent":[1,0,0],"path":[[-2,-1],[1,-1],[1,1]],"width":0.5,"feature":{"kind":"groove","depth":0.5},"name":"panel_line"}},"output_prefix":"line"}]}
{"command":"resolve","name":"line.floor"}
{"command":"resolve","name":"line.walls"}
JSONL
```

All responses must have `ok:true`; the floor contains one face and walls contain
six. This right-angle strip has footprint area `0.5 * (3 + 2) = 2.5`, giving final
body volume `192 - 2.5 * 0.5 = 190.75`. Check every response and cardinality before
using its result. Remove `--reference` to request the configured GPU executor;
adapter or execution failure does not choose a CPU fallback.

For a rib, replace `feature` with `{"kind":"rib","height":0.5}`. Its terminal face
role is `cap`, and the same path adds volume `1.25`. Independent disjoint footprints
can share a support face, including faces already carrying named pocket or raised
profile holes. Crossing, touching or enclosing an existing hole rejects.

## Geometry and precision limits

- The path contains **2..32 finite points**, producing a footprint of 4..64 vertices.
  It is open; do not repeat the first point to request a closed path. Curves, closed
  loops, branches, variable width, round/bevel joins and round/square end caps are
  unavailable. Sample curves explicitly and satisfy the same corner checks.
- Ends are **butt caps** at the endpoint's perpendicular line. Corners are **miter
  joins**: the two offset support lines meet on each side. The corner displacement
  may not exceed **four half-widths**. Near reversals reject; they are not clipped
  or silently replaced by another join type.
- Width, depth and height must be finite and positive. Zero-length segments,
  centerline self-crossings or contacts, collapsed/reversed inner offset segments,
  and any represented footprint self-crossing or contact reject. Very short turns
  therefore may need a narrower width or a longer segment.
- The footprint must be strictly contained in the support face and avoid all
  existing holes. Solid intersection and orientation certification reject a groove
  that reaches another boundary or void and a rib that collides with other geometry.
  These operations do not invoke Boolean union, remeshing or implicit trimming.
- Source meshes are limited to **4096 faces / 16384 triangulated triangles**, and
  each retained support face has at most **16 named holes**. The footprint name is
  unique on that face and contains 1..64 ASCII alphanumeric, `_`, `.` or `-` bytes.
- Offset construction uses f64, then audits represented f32 coordinates. The error
  bound is `2e-6` times the smallest width or centerline/offset segment length and
  absolute local coordinates are bounded by `1e8` times that scale. The solid editor
  separately audits world coordinates relative to depth/height and footprint edge
  lengths. Features whose size cannot be represented reliably reject.

## Attributes, roles and replay

The operation uses the same integrated solid editing and affine chart transfer as
[profile pockets](profile-pockets.md) for grooves and [raised profiles](raised-profiles.md) for ribs.
The support face retains its ID, original boundary corners and existing holes;
unrelated source geometry and attributes are preserved. Material follows the source
face. The floor/cap inherits source shading and projected affine UV0, UV1 and color
fields. Non-affine source charts reject, and generated chart transfer must satisfy
the pocket editor's f32 residual audit. Walls are flat shaded with perimeter/height
UV0 strips, optional generated UV1 strips and interpolated source colors. Generated
edges are seam-marked and fully creased.

Both modes publish `rim`, `walls` and `faces` face roles. Grooves publish `floor`
and an empty `exit_rim`; ribs publish `cap`. `rim` is the retained support face,
not its individual boundary faces. Vertex and edge roles name `rim` and `floor`
or `cap`, exposed as `vertices.rim`, `edges.rim`, etc. Newly generated faces trace
provenance to the support face. A path with N points has 2N walls and 2N vertices
in each terminal ring. Resolve and count-check these revision-scoped roles instead
of persisting generated IDs.

Program parameters can drive anchor, tangent, every path coordinate, width and
depth/height. Regeneration recomputes the footprint and all validation. Preview,
atomic failure, request replay, undo/redo and native persistence follow the normal
[document contract](modeling-foundation.md). CPU planning constructs a bounded
recipe; the configured executor evaluates the complete recipe, followed by CPU
publication validation. Reference/GPU agreement is checked separately from the
analytical volume, corner and attribute expectations in the focused tests.

For cyclic perimeter channels with an editable central island, use the separate
[closed path feature](closed-path-features.md) operation. It checks inner and outer
offset progression and constructs an annular floor/cap with shared topology.
