# Rounded connected bevels

`rounded_bevel` adds sampled circular edge strips to one connected edge network on
closed, trivalent planar neighborhoods. It accepts nonorthogonal and reentrant
edges, two- and three-edge junctions, and partial-chain terminations. Optimization
remains paused.

Width is the perpendicular tangent setback in each incident source face. It is
**not a radius parameter**: the circle radius also depends on the angle between
the source faces. `segments` controls the edge strip's angular samples (2–16).
The sampled strips are cylindrical. Junctions use radial samples about an
offset-plane support center. Compatible convex equal-radius three-edge corners
are sampled spheres; general corners use varying-radius transitions. These do
not guarantee rolling-ball geometry or tangent continuity. A terminated strip
intersects the retained endpoint face plane. Unstable radial visibility,
hemisphere, fold or intersection checks reject the candidate.

Use `describe_operation` before choosing inputs:

```json
{"command":"describe_operation","operation":"rounded_bevel"}
```

The direct Rust/JSON operation takes `edges`, `width`, and `segments`. The document
selection wrapper takes `width` and `segments`; a program edit additionally uses a
count-checked edge target. Keep generated IDs out of replay dependencies. For
example, this operation payload belongs inside an edge-targeted program step:

```json
{"kind":"rounded_bevel","width":{"parameter":"bevel_width"},"segments":4}
```

The selection must contain 1–64 connected edges. Endpoints must have three incident
edges on a closed oriented mesh, with planar unholed incident faces and no incident
creases. Source meshes have at most 8,192 vertices/faces; generated junctions have
at most 65,536 faces and 32,768 added vertices. Radial patches require a stable
visibility kernel and one open hemisphere. Represented-position, fold, overlap
and full publication checks can reject a candidate. Oversized widths
are rejected; the engine does not clamp them. An unsuccessful document edit leaves
the committed document and revision unchanged.

Output roles are `faces`, `modified_faces`, `bevel_faces`, `junction_faces`, and
`termination_faces`. Native documents advertise `rounded_bevel_v1`, including
use retained in history and request receipts. Retained face identity and each
face’s UV0/UV1/color charts use signed affine
source-corner stencils, including bounded reflex-corner extrapolation. Generated
patches receive fresh planar charts: UV1 equals UV0 when present, and constant
colors use the lowest-ID parent’s arithmetic corner mean. That parent also
supplies material and shading. Optional channels must be present on every
incident parent or absent on all of them. Generated edges are seams. The fixture
below checks retained charts and generated-channel policy with distinct cap
palettes. Remote geometry and channels remain unchanged. The [straight connected chamfer](connected-bevel.md)
and [edited opening rim](edited-opening-rims.md) tools retain separate contracts.

The equipment housing fixture (`artifacts/rounded-connected-bevels/README.md`, archived)
combines an angled shoulder, a side grip recess, a removable service plate on
four reusable standoffs and three independently finished openings. Count-checked
semantic edge bounds select the housing network. Dimensions and bevel width
regenerate construction. A separate pre-cavity probe authors UV1, colors and
distinct cap materials before rounding to measure transfer. The final housing
rounds, insets the retained top cap, extrudes it inward .55 units, then authors
affine UV1: the existing region tools require attribute-free input.

The fixture checks GPU/reference agreement, independent source-plane circular
samples at both strip ends, retained affine charts, generated-channel policies,
transactions, native continuation, GLB corner channels and actual Godot import.
The standoffs contact the cavity floor and service plate underside; measured
clearance keeps the plate inside the cavity opening. The plate does not form a
seal. Assembly is a placement manifest and does not union parts, provide a
snap-fit socket, or verify a removal path.

General radial corner interiors use a conservative radius cap inside globally
supporting source planes. They remain sampled transitions without a universal
rolling-ball construction. The final housing material selects every cavity-wall
face; earlier rounding outputs alone do not include newly generated region walls.

See the verification record (`artifacts/rounded-connected-bevels/verification.md`, archived)
for the execution evidence and limits of the recorded attempt.
