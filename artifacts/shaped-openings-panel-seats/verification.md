# Equipment enclosure verification

The accepted [attempt04](verified/attempt04/report.json) exercises concave profile
offsets with a named hole, three shaped slot rims on a multi-hole housing cap, and
a matching concave seat, cover and gasket. An explicit append-profile constructor
composes the independent profile-derived parts. Optimization remains paused.

## Geometry and editing

The authoring mesh contains 318 vertices and 255 logical faces. GPU and reference
results match exactly for positions, UV0, UV1 and all other compared fields at both
parameter settings; the unchanged comparison tolerance is `2e-6`. Collapsed lip
geometry and out-of-bounds parameters reject without changing published content
or revision. Undo/redo restore exact meshes, and native reopen plus continued
parameter editing passes.

The enclosure has seven reusable parts and ten instances, totaling 672 exported
triangles. The parameter change increases housing width/depth, panel scale, cover
gap, rim width and trim offset. Both default and resized authoring meshes have
closed oriented boundaries, no represented-surface intersections, complete UV1 and
color channels, and open access/vent bores. Assembly restores deliberate support
contact; it does not Boolean-union components.

The [independent geometry audit](verified/attempt04/independent-geometry-audit.json)
checks actual output corners against adjacent source edge-line equations, integrates
oriented boundary volumes independently of the engine triangulator, and checks
assembled XY alignment and support heights. On both GPU and reference meshes:

| Measurement | Default | Resized |
| --- | ---: | ---: |
| Cover gap | 0.03125 | 0.046875 |
| Remaining gasket support margin | 0.0625 | 0.046875 |
| Cover top relative to seat top | -0.09375 | -0.09375 |
| Rim profile rings checked | 12 | 12 |

Maximum offset residual is `1.1921e-7`, volume residual is `1.9315e-9`, and measured
support-height residual is zero. The audit checks both boundaries of the concave
trim profile and every sampled rim band. These bounds apply to represented
polygonal surfaces, not unsampled smooth surfaces or physical gasket compression.

## Export and visual inspection

The [GLB buffer audit](verified/attempt04/independent-export-audit.json) verifies
all 1,908 reusable-mesh corner records against source position/UV0/UV1/color tuples,
material parameters, triangle counts, and normal/tangent frames. Neither UV channel
has collapsed triangles; no overlap-free atlas or uniform-density claim is made.

[Khronos glTF validation](verified/attempt04/enclosure.glb.validation.json) reports
zero errors, zero warnings and 26 informational notices. [Godot 4.7 import](verified/godot-enclosure/report.json)
passes all ten instance transforms, mesh bounds, materials, attributes and 672 triangles.

The orchestrator visually inspected the [assembled enclosure](verified/attempt04/enclosure-assembled.png)
and [exploded enclosure](verified/attempt04/enclosure-exploded.png) using actual
GLB buffers. The [exploded-export proof](verified/attempt04/exploded-proof.json)
confirms identical mesh/material definitions and binary geometry; only instance
placement changes. Viewers use material-group colors for geometry inspection,
not textured beauty rendering. Decorative trim and support parts may intentionally
overlap other assembly components.

## Source verification

The [full workspace suite](verified/source-checks/report.json) passes **544 tests,
zero failures and one existing ignored manual GPU diagnostic** across 155 result
groups. Strict workspace Clippy and formatting pass. [Source hashes](verified/source-checks/source-hashes.json)
record the Rust/WGSL sources, Cargo manifests, fixture inputs and audit scripts.
The tested acceptance binary is unchanged after the full suite. Release validation
used `CARGO_PROFILE_RELEASE_LTO=off`; repository build configuration is unchanged.

## API coverage

The [API/documentation audit](verified/schema-final/report.json) checks 19 schemas,
62 operation contracts, 36 game contracts, 81 recorded/documented requests, three
JSON guide examples and local links. Operation schemas, CLI capability entries
and contract keys agree exactly. The final binary hash matches the acceptance input
manifest. All four new native capability guards are included.

## Review and compatibility

Three Sol 6.1 agents implemented the features in isolated worktrees; the orchestrator
reviewed and integrated them, with additional cross-review. Review tightened continuous
offset-motion certification to exact rational interval bounds, added residual fit
precision checks, preserved the legacy rectangular-rim numerical construction,
bounded shaped-rim color interpolation, and made bore tolerances local to the opening.
Regression cases cover those fixes.

The [previous receiver checkpoint](verified/legacy-reopen/report.json) reopens with
its mesh unchanged and the new native capability suffix added. Legacy convex
`profile_offset` and rectangular `opening_rim` remain separate operations.

Attempts01/02 exposed fixture composition limits: initial topology had to precede
the legacy hollow-extrusion attribute guard, and the existing profile primitive
requires an empty document. The explicit append-profile constructor resolves the
second limitation without changing that legacy contract. Attempt03 referenced an
extrusion output role that does not exist; attempt04 uses a bounded trim query.
Geometry tolerances were not loosened.

See the [modeling contracts](../../docs/shaped-openings-panel-seats.md) for bounds.
Offsets preserve topology or reject; rim corners are explicit miters; panel seats
consume isolated planar outlines. Failed program replay preserves published mesh,
revision, history and receipts, while the existing allocator may reserve provisional
IDs. Append-profile validates surface intersections, not solid containment.
