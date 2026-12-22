# Connected curved profiles and directional shells

These operations extend the modeling sequence from a detailed surface to a closed,
editable body. They preserve the older profile and shell operations and their
replay behavior. Optimization remains paused.

Discover `quad_profile_network_blended` and `directional_quad_shell` through
`describe_operation` before constructing requests. Both have direct Rust operations,
named-selection edits and Scalar program edits. Native content, history and request
receipts require `modeling_composition_v1`. Geometric controls retain f64 through
program compilation and native persistence. Planning and publication validation
remain on the CPU; recipe execution uses the configured executor.

The separate [flexible profile extension](extended-profiles.md) adds bounded oblique
Y junctions, varying section stations, closed annular circuits and true boundary
outlets to the curved section vocabulary. Its operation and native capability are
separate from the composition operations described here.

## Connected wall sections

`quad_profile_network_blended` takes a face disk, a separate graph edge selection,
and the same `params` shape as [curved profile sections](curved-profile-sections.md).
Programs independently resolve count-checked face and graph targets. Direct
operations use `parameters: {faces, edges, params}`; named-selection and program
edits use a separate `graph` and `params` beside `kind`.

The graph can contain one through 32 edges in a supported planar tree, including
turns and branching junctions. Wall depths attach to corresponding contour bands
through shared miters. They are not inferred by projecting generated points onto
the nearest graph edge. Run and junction interiors retain their authored section;
only explicit leaf domains apply the common Hermite depth fade.

The selected source remains a bounded convex planar quad disk. Leaf domains must
not overlap each other or cross unrelated runs. Section stations, legacy support
fractions, boundary mouths and non-taper caps reject. Existing angle, correspondence,
field, displacement, f32 precision and contact bounds still apply. A graph having
the right number of edges does not guarantee its spatial layout is supported.

The new cap policy uses a ten-quad core with four regular interior grid controls
and conforming samples
through adjacent cap bands. It preserves the authored width, floor width, signed
depth and taper distance. `end_blend.pole` controls interior grid placement;
`vertices.end_grid_controls` identifies those controls. They are not the legacy
valence-three poles. `end_blend_rows`, `end_blend_core` and `end_row_N` retain their
face-role meanings. Use `vertices.junctions` and `vertices.turns` for the authored
graph centers. Boundary and collar extraordinary vertices can remain; finite
quad sampling does not establish analytic tangent continuity. Turns, T and X layouts
are exercised; arbitrary oblique Y layouts are not guaranteed. Extra annular rows
can form a valid cage yet fail a subsequent subdivision precision check. The
composed example uses no annular rows.

## Shell the detailed source

`directional_quad_shell` takes one complete connected open quad sheet and explicit
parameters:

```json
{
  "kind": "directional_quad_shell",
  "params": {
    "thickness": 0.0625,
    "placement": "centered",
    "direction": [0, 0, 1]
  }
}
```

This is the named-selection/program operation shape. Direct operations wrap
`faces` and `params` in `parameters`. Program thickness and each direction
coordinate accept Scalar controls. Direction must be finite and nonzero; its
magnitude has no effect. Placement is `inward`, `outward` or `centered`.

Both ideal skins translate the already detailed source along the normalized
direction. Thickness is the Euclidean distance between corresponding front/back
vertices along that direction. At a triangle with unit normal `n` and normalized
direction `d`, ideal normal-plane separation is `thickness * dot(n,d)`. This can
be much smaller than the authored thickness. Use [quad shell](quad-shell.md) for
its existing averaged-normal thickness semantics.

Every deterministic source triangle must have `dot(n,d) > 1e-8`. Tangent/opposed
faces reject; the operation is not a general shell for surfaces that fold back
over the direction. There are no weights, implicit normal fitting, thickness
clamping or self-intersection repair. Existing quad-shell resource, conditioning,
represented-position, fold, contact and closed-incidence checks remain intact.
Small features under oblique translations can still fail f32 precision checks.

Skin corner UV0/UV1/colors, materials, shading and construction diagonals follow
the existing quad-shell policy. Rim charts use physical boundary length and
directional thickness. Consume `front`, `back`, `rim`, `faces` and corresponding
`vertices.front`/`vertices.back` roles; resolve them again after regeneration.

The [editable branched panel](examples/modeling-composition.jsonl) authors its
surface detail before shelling, then orients, bends and subdivides the resulting
body. It uses semantic graph selections and does not store generated numeric IDs.

The [native Blender composition suite](blender-comparison.md#composed-modeling-workflow)
compares a separate shared cut/bevel/shell/bend/subdivision fixture, with its end,
UV and tessellation differences recorded explicitly.

The verification record (`artifacts/modeling-composition/verification.md`, archived) includes
finite end-quality measurements, exact executor comparisons and explicit limits.
