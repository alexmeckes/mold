# Nonplanar guided quad fill

`nonplanar_quad_fill` closes a four-sided spatial boundary using a structured
Coons quad patch. It accepts genuinely nonplanar boundaries, including twisted
corner layouts, while preserving every source boundary sample exactly. An explicit
unit `projection_normal` defines positive orientation and requires a nonfolding
projection. Planar boundaries are also supported. The separate
[planar operation](guided-quad-fill.md) retains its planar boundary requirement.

Discover it with
`{"command":"describe_operation","operation":"nonplanar_quad_fill"}`.
Select 8..256 distinct edges forming one connected closed boundary. Each edge
has one incident face. Specify four `corners` in the desired fill winding,
opposite the incident source face winding. Each geometric anchor must identify
exactly one selected boundary vertex within positive `anchor_tolerance`; the four
anchors must identify distinct vertices. Traversal from corner zero determines
bottom, right, top and left sides. Opposite side segment counts must match, each
in `2..64`. Counts are derived; no boundary samples are removed or inserted.

The baseline is the four-sided Coons interpolant `C(u,v)`, with discrete boundary
samples at uniform parameter intervals. Interior positions are:

```text
C(u,v) + B(u,v)*bulge + sum(T_i(u,v)*tangents[i])
B = 256*u²*(1-u)²*v²*(1-v)²
T_bottom = 16*u²*(1-u)²*v*(1-v)²*(1-2v)
T_right  = 16*v²*(1-v)²*(1-u)*u²*(2u-1)
T_top    = 16*u²*(1-u)²*(1-v)*v²*(2v-1)
T_left   = 16*v²*(1-v)²*u*(1-u)²*(1-2u)
```

`bulge` and each `tangents` entry are finite world-space vectors. All corrections
vanish on the boundary. The bulge basis has zero boundary derivatives and value
one at the center. Each tangent basis has unit inward derivative at the middle
of its side, zero derivative at other sides and zero center value. Thus bulge
sets center displacement independently of the four additive side derivatives.
These are sampled controls: on a two-segment side there is only one interior row,
and center-zero tangent controls cannot add samples to reveal an unsampled shape.
Use at least four segments on each side to observe all four independent controls.

`params.projection_normal` must be finite and unit length within `1e-4`.
It must agree with the corner orientation. Every generated triangle must have
strictly positive projected area along it, before and after f32 representation.
This is an explicit bounded graph-like patch contract; boundaries or controls that
fold in the chosen projection reject. A different positive projection may admit
a different spatial boundary. Spatial validation rejects intersections with the
source and between generated surfaces. Stored quad diagonals support curvature
subject to the kernel's ordinary bounded warped-quad validation.

Resource limits precede expensive source validation: 4096 source faces, 16384
source vertices, 32768 source edges and 16384 derived source triangles. Output is
at most 3969 new vertices and 4096 quads. F64 target triangle edge lengths and
altitudes define the final minimum scale. Original boundary/control coordinates
and individual Coons/control terms are bounded by `1e8` times that scale before
cancellation. F32 placement error is bounded by
`2e-6` times that scale. Invalid geometry and precision failures publish nothing.

Existing topology, vertex positions, UV0, UV1, colors, materials, shading and
source seam/crease fields remain exact. Generated faces use explicit `material`,
flat shading and `ZeroTwo` quad diagonals. New UV0 is the continuous unit `(u,v)`
chart. Boundary owners must uniformly have UV1 or uniformly omit it, and likewise
for colors; mixed channel presence rejects. When present, new UV1 matches UV0
and generated colors are opaque white. Existing corner fields are never blended
or overwritten. Generated patch ancestry contains the boundary owner faces.

Face role `fill` contains all patch quads; edge role `boundary` identifies the
reused selected loop; vertex role `interior` contains new interior samples.
Selection edits consume edge selections. Direct/selection operations and program edits nest controls inside `params`.
Programs accept count-checked edge targets and scalar expressions for corner anchors, tolerance, bulge and tangent vectors.
Regeneration resolves the boundary again; generated IDs are revision scoped and
must be handled losslessly as u64 values.

Run the nonplanar enclosure example, including parameter regeneration:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/nonplanar-quad-fill.jsonl
```

[Focused geometry tests](../crates/mesh-model/tests/nonplanar_quad_fill.rs) check an
independent saddle boundary and nonzero tangent/bulge position, complete boundary retention, closed-body
edge incidence, generated fields and rejection. See the [agent guide](agent-guide.md)
and [program guide](parameterized-modeling.md) for atomic replay and recovery.
