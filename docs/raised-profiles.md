# Integrated raised planar profiles

`raised_profile` adds an outward pad, rib or tab to one ordinary planar face of a
closed oriented solid. The footprint is strictly contained in its filled area.
The support face becomes a retained rim with a named hole; walls and a cap share
its new boundary vertices. This produces one integrated surface without an
intersecting appended solid.

The direct operation is `Operation::RaisedProfile { face, params }`. The selection
wrapper requires exactly one face. Programs use `Edit::RaisedProfile` with a
count-checked semantic target on the enclosing edit action. Its parameter wrapper
supports scalar expressions for anchor, tangent, profile dimensions and height.
Use [discovery](agent-guide.md#discover-before-constructing-requests) for exact
schema shapes and [parameterized modeling](parameterized-modeling.md) for targets.

`params` contains `anchor`, `tangent`, `profile`, `height` and `name`. The anchor is
projected onto the support plane; the normalized projected tangent defines local
X, and outward normal cross X defines local Y. Height is finite, strictly positive
and measured outward from that plane. The same projected anchor can place a pad
on a recessed pocket floor. A raised-profile tab must remain inside its
support boundary. For a rectangular mounting ear beyond the outline, use the separate
[attached edge flange](edge-flanges.md) operation and its orthogonal local contract.

Footprints use the existing [profile shapes](profiles-and-holes.md), with one
simple loop of 3–64 sampled corners, including concave polygons and rounded shapes.
The support may already have named holes. The new footprint must neither touch,
cross nor contain another hole, and must lie strictly inside the outer boundary.
The name is unique on that face, uses ASCII alphanumeric/underscore/dot/hyphen
characters, and has 1–64 bytes. The retained rim supports at most 16 holes and
1,024 total boundary corners.

Inputs are limited to 4,096 faces and 16,384 derived triangles. Complete input and
candidate validation checks represented triangle contacts, topology, attributes,
closed shells and alternating solid/void orientation. A pad cannot intersect a
remote surface, another pad, or an enclosing shell. Unsupported contacts reject
the whole edit. The smallest sampled edge and height define the precision scale;
f32 coordinates must have rounding error at most `2e-6` times that scale and
magnitude at most `1e8` times it.

Retained source corners, remote faces and existing edge policies survive. New rim
and cap corners sample the support's affine UV0, optional UV1 and color fields.
The cap inherits material and shading. Walls inherit material, use flat shading,
and copy support colors along each vertical rail. Their generated UV0 strip uses
cumulative perimeter length as U and outward height as V; UV1 uses the same strip
when the support has UV1. All new rim, cap and rail edges are seams with crease 1.
The affine-field, coefficient and generated-transfer residual audits are the same
as [profile pockets](profile-pockets.md#attribute-policy). Non-affine source fields
reject explicitly. Generated walls and cap follow source optional channel presence.

Face roles are `rim`, `cap`, `walls` and `faces` (all changed/generated faces).
Vertex and edge roles are `rim` and `cap`. Generated faces retain support provenance.
Document output names include `pad.cap`, `pad.vertices.cap` and `pad.edges.cap` for
`output_prefix: "pad"`. Re-resolve those names after each regeneration.

Geometry planning and validation run on the CPU; construction uses the configured
recipe executor. Focused tests cover independent added volume, opposite closed edge
incidence, concave footprints, existing holes, a pad on a pocket floor, affine
attribute samples, protected edges, semantic replay and atomic rejection. Run:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-model --test raised_profile
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-document --test raised_profile
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-gpu --test raised_profile -- --nocapture
```

The first two commands explicitly use reference recipe execution. The third
requires an actual GPU adapter and compares its output with reference execution.
