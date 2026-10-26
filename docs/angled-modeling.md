# Angled cuts, complex operands and partial fillets

This milestone extends core modeling. Optimization remains paused. Rust performs
bounded exact clipping, frame calculation, topology planning and full validation;
the configured GPU executor constructs the final recipes. No GPU speedup is claimed.

## Concave Boolean operands

`Operation::BooleanSolid` and program `boolean_body` now accept concave operands,
including hollow swept bodies, edited parts and nested cavity shells. Both operands
must be nonempty, closed, consistently oriented manifold solids with ordinary planar
faces. They receive the same exact shell nesting certification. The legacy `Boolean`
operation and primitive `boolean` program action retain their convex-input contract.

Each input is limited to 2048 vertices, faces and triangulated triangles. Named body
storage is also bounded to 2048 vertices/faces. The existing shared 4,000,000 clipping
work budget, 192 BSP depth, 8192 intermediate fragments, 4096 output polygons and
4096-bit rational limits remain. Low-level operand roles allow 128 groups of up to
2048 face IDs. Provenance, material, shading, UV and protected-edge policies are
unchanged. See [composable solids](composable-solids.md) for conversion details.

Concavity support is not a guarantee that every valid pair fits these budgets or has
a valid f32 representation. Unsafe rounding, topology collapse, contacts and
self-intersections still reject atomically. There is no epsilon welding.

## Plane cut and bisect

```json
{"kind":"plane_cut","parameters":{
  "origin":[0,0,0],"normal":[0,1,2],"keep":"negative",
  "cap":true,"cap_material":2,"separation":0
}}
```

The plane is `dot(normal, position - origin) = 0`. Its normal must be finite and
nonzero; it need not have unit length. The input must be a closed oriented solid.
Exact rational classification and intersection determine the retained geometry.
`positive` and `negative` keep the corresponding half-space. Coplanar exterior
faces belong to their material's inward half-space; a tangent cut may produce an
empty result. Uncapped results intentionally expose boundary edges.

`keep: "both"` requires a positive `separation`. It translates the positive and
negative halves along the unit normal by plus/minus half that distance, publishing
two separated sets of components in one mesh. This avoids coincident internal caps.
Single-side cuts require zero separation. Both halves and the combined result receive
full validation; a gap too small to survive f32 conversion rejects.

Caps follow the reversed cut boundaries. Exact projected containment groups holes
under their innermost outer ring, retaining hollow cross-sections rather than filling
the airway. Limits are 64 cap rings per half, 3..64 corners per ring, and 16 holes per
cap face. Caps receive the requested material, flat shading, projected world-coordinate
UVs and seam-marked borders. Generated hole names are `cut_hole_0`, etc.; they are not
persistent profile-hole identities. Source fragments retain source face ancestry.

Face roles: `faces`, `positive`, `negative`, `caps`. The program action uses the same
fields without `parameters`, with scalar expressions for origin, normal and separation.

## Face-local features

`FaceFeature` supports counterbores, countersinks and hollow bosses on an ordinary
planar face of a closed oriented source solid, including holed faces. Its parameters are `face`, `feature`, `anchor`,
`tangent`, `offset`, and `material`.

- `anchor` is a world-space point projected onto the selected face's plane.
- Local X is the normalized projection of the world-space `tangent` onto that plane.
- Local Z is the outward face normal; local Y is Z cross X.
- `offset` is expressed in those local X/Y/Z coordinates.
- Bores enter along inward Z; bosses grow along outward Z. The polygon's first radial
  sample follows local X. Parallel or nearly parallel tangent directions reject.

The frame defines placement, not attachment: an offset may place a feature outside
its reference face. Depth, recess depth and overlap are explicit. A positive local-Z
offset starts a hole cutter above the surface and consumes that amount of its depth;
there is no hidden overshoot or automatic through-all extent. A negative offset can
provide explicit overlap for a boss.

Frame math remains f64 until final placement/vertex conversion; both the projected
anchor plus offset and sampled vertices receive dimension-relative error checks. Counterbores and
countersinks use one connected head/shaft cutter; bosses use staged union/subtraction.
The same feature parameter and dimension-relative precision bounds as
[mechanical features](mechanical-modeling.md) apply. Arbitrary frame orientations are
accepted as inputs, but Boolean budgets and representability can still reject a result.

For selection/program edits, use `kind: "face_feature"` with a face target. A target
may resolve to 1..1024 consistently oriented coplanar fragments, so a prior hole can
split the reference face without invalidating the next feature's frame. Mixed planes,
reversed normals and declared warped quads reject. The low-level operation takes one
resolved face. Programs parameterize the feature, anchor, tangent and offset.

Outputs include `faces` and surviving feature surfaces such as `head.wall`,
`shaft.wall`, `head.bottom`, `shaft.top`, `boss.wall`, and `bore.wall`. Some cap roles
are absent when those surfaces do not survive clipping. One-piece hole cutters do
not create artificial internal shaft/head caps.

## Partial rounded fillets

`FilletEdges { edges, radius, segments }` / `fillet_edges` rounds a connected convex
orthogonal chain or closed cycle. Each selected vertex must have mesh degree three
and selected degree one or two. It supports 1..256 unique edges and 1..16 segments.
Incident supporting planes/directions must be orthogonal; affected faces must be
ordinary unholed polygons. [Rounded-edge modeling](rounded-edge-modeling.md) adds
seam/optional-channel transfer and bounded crease handling; creased degree-two
junctions remain unsupported.

Degree-one ends terminate in their existing end plane, whose boundary and UVs are
updated to follow the arc. Degree-two turns share sampled cylindrical miter curves.
These miters are not spherical patches and may retain a visible crease. Use the
existing `fillet_network` for complete orthogonal trivalent networks with spherical
corners. Branches, nonorthogonal chains, concave junctions and variable radii remain
unsupported. Radius must fit the existing chamfer planner's half-edge-length bounds.

Fillet strips retain quads. End faces remain polygons. Radius-relative conversion
checks and full geometry validation run before publication. Roles are `fillet_faces`,
`modified_faces`, and `end_faces`; material and shading follow the supporting faces.
Applying a later non-rigid affine transform changes the circular fillet shape.

## Programs, persistence and verification

All operations are available in typed Rust and headless JSONL APIs. `schema` exposes
syntax and semantic contracts; `capabilities` advertises the new operations. New
operation data requires native capability `angled_modeling_v1`, including saved
history and retained abandoned requests. Older compatible checkpoints upgrade on load.

The [duct program](../artifacts/angled-modeling/duct-program.json) exercises a swept
hollow body, oblique trim with an annular cap, a mounting flange with partial rounding,
face-local countersinks and a concave notch cutter. It uses named semantic selections
and bounded parameters. Verification details are recorded with the workflow artifact.

The primary combined fixture uses four-segment countersinks and two-segment fillets.
Its flange receives an explicit shear, so its circular roundover becomes elliptical;
the later face-local countersinks are circular samples in the new face frame. The
concave notch precedes the duct union and holes to stay within the clipping budget.
Higher-segment and alternative-order compositions can exceed that budget; retained
rejected fixtures and a small-flange rounding rejection document these limits.
