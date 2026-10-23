# Wrist topology verification

The [editable wrist workflow](../../docs/wrist-housing.md) combines tapered bevel
tips, pinned quad collar resampling, an unequal all-quad bridge and faceted physical
support offsets, followed by a wall shell. Optimization remains paused. Topology
planning and validation run on the CPU; the configured GPU executes construction
recipes. There is no silent reference fallback or new performance claim.

The [acceptance report](verified/report.json) passes explicit CPU reference and actual
**Apple M5 Pro / Metal** execution: all 22 complete mesh snapshots per backend match
exactly, and exported GLBs are byte-identical. The full workspace regression passes
**1,068 tests, zero failures and one existing ignored manual diagnostic**; see the
[workspace record](checks-final/summary.json) and [counted results](check-totals.json).

Both parameter cases have two closed oriented components, 283 vertices, 834 edges,
553 logical faces and 562 rendered triangles. The body wall has 544 triangle faces
and Euler characteristic zero; the separate rail has nine logical faces and Euler
characteristic two. All volumes are positive. The two transition operations each
publish 28 genuine quads before the later support cut and triangle-shell step.
The final result is deliberately mixed polygon topology, not an all-quad promise.

Independent checks cover source-perimeter membership, exact resampling pins and
fixed opposite boundary, 24 shared bridge boundary edges, source face/field retention,
32 support-loop samples at physical distance on their original facets, preserved
surface area, analytic removed bevel volume, and all 136 paired thickness samples.
Preview isolation, replay, parameter regeneration, failed geometric replacement,
undo/redo, native reopen and continued editing pass on both executors.

Sol 6.1 agents implemented the geometry and performed cross-review; root reviewed
shared API registration, parameter targets, persistence, documentation and the combined
workflow. Review corrected an overly broad repeat-resampling rejection claim and
strengthened the workflow perimeter oracle from a radius test to source-vertex
membership. A shared interior ring prevents straight-corner pseudo-quads in transitions.
Focused reference tests cover 6 taper cases plus 6 legacy variable-bevel cases, 7
transition/resampling cases and 8 surface-support cases. They include exact planar
areas and shell volumes, source affine UV1/colors, true quad corners, both bridge
argument orders, compatible warped-facet unfolding, nonuniform rails, malformed
inputs, numeric bounds and continuation. Document focused tests pass semantic target
validation, atomicity, replay and native recovery.

Both [CPU](verified/reference/wrist.glb.validation.json) and
[Metal](verified/gpu/wrist.glb.validation.json) exports pass glTF Validator 2.0.0-dev.3.10
with zero errors and zero warnings. Each has four informational messages for unused
tangents/UV0 on two untextured materials. The actual [GPU viewer](verified/gpu/viewer.html)
was reviewed in [wireframe](verified/gpu/wrist-wire.png) and [shaded](verified/gpu/wrist-solid.png) views.
A separate [quad-cage viewer](verified/gpu/quad-cage/viewer.html) shows the 88-quad body
before support partitioning and thickness. Its [report](verified/gpu/quad-cage/report.json)
confirms an actual-Metal rerun of the first seven program steps exactly matches the
retained acceptance mesh; the [capture](verified/gpu/quad-cage/wrist-quads.png) exposes
logical transition edges without the later shell triangles.

The [schema audit](schema-audit/report.json) passes 20 schemas, all 119 operation
contracts and 293 example requests; its initial link audit covers 110 Markdown files
and 784 links. The [final documentation audit](documentation-links.json) includes
the completed evidence links. The [source manifest](source-manifest.json) records
the reviewed source, fixtures, drivers and evidence hashes.
The first [formatting attempt](checks-format/summary.json) stopped on test formatting,
which was corrected. Formatting, 24 Python runner checks and strict workspace Clippy
pass in the final run, together with the full Rust regression and explicit reference
and actual-Metal integration smoke checks. The smoke meshes match exactly.

The frozen release CLI hash is
`05c7099dcde9cd57f2e662cc52a08b6babd3510a1767989f78137d0209bdfce6`.
The pinned Rust toolchain is 1.98.1; verification uses `CARGO_PROFILE_RELEASE_LTO=off`
without changing Cargo profiles or lockfile. The schema audit uses the existing
`/tmp/geometry-schema-venv/bin/python` with `jsonschema`. Khronos glTF validation uses
`/tmp/geometry-gltf-check/node_modules/gltf-validator/index.js` and the retained
[validation driver](validate-glb.cjs). The fixture uses UV0/materials; optional UV1/colors
are exercised by model tests rather than claimed in this asset.

Reproduce from the workspace root, using fresh ignored output paths:

```sh
python3 scripts/check.py gpu --out artifacts/local/wrist-checks-new
python3 artifacts/wrist-primitives/verify.py --out artifacts/local/wrist-acceptance-new
python3 artifacts/wrist-primitives/verify-schema.py --out artifacts/local/wrist-schema-new
```

Limits remain explicit: convex trivalent open-rim bevel chains, even coarse 2:1
transition templates, regular immediate resampling collars and compatible developed
quad support offsets. Support cuts preserve source triangles through mixed partitions;
they are not a general geodesic solver. The coarse fixture demonstrates editable
modeling, not a fitted production assembly. No new Blender parity or scaling claim
is made. Preserve retained evidence and use fresh `artifacts/local/` paths for reruns.
