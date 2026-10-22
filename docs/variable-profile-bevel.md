# Variable profile bevel

`variable_profile_bevel` gives an authored convex rim bevel a separate positive
width at each selected-edge vertex. Use it to taper a shoulder ledge or stepped
armor rim toward narrower endpoints. Optimization is paused.

The direct `Operation::VariableProfileBevel` takes `edges`, an explicit
`reference_face`, and `params` containing:

```text
widths: [{ vertex: VertexId, width: f32 }, ...]
profile: [[x, y], ...]
```

Widths cover every vertex of the selected chain or closed rim exactly once;
missing, repeated and unrelated vertices reject. Widths are finite and strictly
positive. A zero-width endpoint is unsupported and rejects explicitly. Widths
are never clamped. The profile has 2–17 normalized samples from `[0,1]` to
`[1,0]`, moving monotonically right/down without duplicate samples. Horizontal
and vertical steps are supported. For example:

```json
[[0,1],[0,0.75],[0.25,0.75],[0.25,0.25],[0.75,0.25],[1,0]]
```

Width is the signed perpendicular plane offset used by
[angled profile bevel](angled-profile-bevel.md). At vertex `V` with width `w`,
reference normal `n`, selected-side normals `m`, and sample `[x,y]`, the shared
miter point `P` satisfies:

```text
n · (P − V) = −w*y
m · (P − V) = −w*x
```

An unselected termination-side plane has zero offset. Three plane equations
solve each corner, preserving the exact authored cross section and placing
open-chain terminations in their original source planes. Each sample station
joins the corresponding corner samples by a straight edge. Interpolating along
that edge linearly interpolates its endpoint widths and plane offsets. The
miter can move stations along the original source edge, so the interpolation
parameter follows the generated strip station, rather than an assumed original
edge coordinate.

Each profile band remains one editable quad. Unequal corner widths can make
that quad nonplanar; its persistent `zero_two` diagonal declares the two
piecewise planar triangles actually represented by the kernel. This is a
sampled surface, with no implicit subdivision or exact smooth bevel. The two
represented triangles must pass the kernel's exact fold and projected boundary
checks. Reference, selected-side and termination faces are reconstructed in
their original planes with shared vertices; no disconnected overlay is added.

The bounded source contract matches angled profile bevel: a connected selection
of 1–64 unique edges on a convex planar reference face with at most 128 corners,
closed uncreased trivalent selected vertices, simple planar touched faces,
globally convex supporting incident planes and stable three-plane miters. At
most 65 width-bearing vertices occur in a connected 64-edge selection. Nontrivalent,
concave, branched, folded or consuming neighborhoods reject. Each corner's width
is less than one quarter of every incident edge length. Retained chart affine
fractions must be nonnegative within tolerance and strictly below 0.4. Miter
travel is bounded by eight local widths. Dihedral sine is at least `1e-3`, and
the absolute three-normal determinant is at least `1e-4`.

Before source validation, budgets bound the source to 8,192 vertices, 8,192 faces,
16,384 edges and 32,768 corners. Input width entries are bounded to 128 before
coverage validation; the connected selection further bounds actual corners to
65. At most 1,105 vertices and 1,024 band quads can be added. The smallest
positive normalized profile change is at least `1e-6`; the smallest width-scaled
feature must also be at least `1e-6` of the largest width. Final ideal triangle
altitudes exceed `max_width*1e-8`, stored triangles retain winding and at least
99.9% of ideal altitude, and f32 error is at most `feature*1e-5`. Source/world
coordinates, intermediate placement terms and generated points are bounded by
`feature*1e8`, using the smallest affected triangle altitude as part of the
feature. Precision guards can reject even exactly representable large offsets.
Whole-mesh topology, represented surface intersection and contact checks run
before publication. Rejected edits publish nothing.

Retained faces keep identity, material, shading and their independent affine
UV0, UV1 and color fields. Nonaffine touched charts reject. Generated quads use
the reference face's material/shading, projected local orthonormal metric band
UV0 charts, the same chart in UV1 when present, and the reference face's mean
corner color. UV1 and colors must each be present on both selected-edge parents
or absent on both. Band boundaries are seams; retained seam rails inherit their
original seams. Unaffected edge metadata remains intact. Modified face ancestry
is self-provenance; generated quads name both incident source faces.

Named face roles are `faces`, `modified_faces`, `bevel_faces`,
`termination_faces`, and `profile_band_0` through `profile_band_15` as present.
A band contains exactly one quad per selected edge, regardless of width changes.
There are no generated edge or vertex roles.

Selection edits use named vertex width groups `{selection,width}`, alongside a
separate named reference-face selection. Program edits use width groups
`{target,width}`; each target is count checked and requires vertices. Reference
and width targets resolve again during parameter regeneration. Group overlaps
reject. Program widths and profile coordinates accept scalar parameters. Use
lossless u64 IDs, revision-scoped references and named outputs for continuation.

Discover the contract with
`{"command":"describe_operation","operation":"variable_profile_bevel"}`.
The [runnable example](examples/variable-profile-bevel.jsonl) tapers a full box
rim from width 0.125 to 0.25 using semantic vertex groups, then regenerates the
narrow width:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/variable-profile-bevel.jsonl
```

Focused model tests use an independent integral of squared linearly varying
width to verify removed volume, check exact corner offsets, interpolate station
midpoints, retain warped quads, audit closed incidence and attributes, and reject
invalid coverage, zero/nonfinite/consuming widths and poor conditioning. These
are CPU reference-executor checks and make no GPU or performance claim.
