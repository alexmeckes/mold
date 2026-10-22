# Shoulder modeling verification

The combined [shoulder workflow](../../docs/shoulder-housing.md) passes explicit
CPU reference and actual **Apple M5 Pro / Metal** acceptance. Optimization remains
paused. Modeling topology and validation run on the CPU; the configured GPU
executes construction recipes. There is no fallback or new performance claim.

The [acceptance report](verified/report.json) records **26 complete mesh snapshots
per backend**, all exactly equal, and byte-identical reference/GPU GLBs. Both
parameter cases produce two closed oriented components, 252 logical quads and
504 rendered triangles. The body has 92 faces and Euler characteristic -2 (three
open passages through a closed wall surface); the separate cover has 160 faces
and Euler characteristic 2. All component volumes are positive and whole-mesh
intersection checks are empty.

Independent workflow checks verify every bevel plane-offset sample, the actual
boundary triangle angle at both types of blend, source geometry/field retention,
shared branch connectivity, all-quad skins/rims and every paired thickness sample.
The maximum measured join angle is 0.612451 radians at the coarse two-span bridge
and 0.141898 radians at the cover; their configured bounds are 0.65 and 0.16.
Focused model tests cover tighter 0.3-radian bridge and 0.01-radian fill joins,
affine/source and generated UV1/color fields, stored diagonals, analytic volume,
malformed inputs, source budgets, precision and contact rejection.

Private preview, request replay, semantic parameter regeneration, atomic failure
inside branch geometry, undo/redo, native reopen and continued editing pass on
both executors. Native tests additionally protect current content, history and
abandoned receipts with `shoulder_modeling_primitives_v1`.

Both [reference](verified/reference/shoulder.glb.validation.json) and
[GPU](verified/gpu/shoulder.glb.validation.json) exports pass glTF Validator
2.0.0-dev.3.10 with zero errors and zero warnings. Each has 12 informational
messages for unused tangents/UV0 on untextured materials. The workflow carries
UV0/materials; optional UV1/colors are exercised by focused model tests. Shaded
and wireframe visual review used the actual [GPU viewer](verified/gpu/viewer.html).

Workspace regression passed: **1,042 tests, zero failures and one existing ignored
manual diagnostic** ([counted results](check-totals.json)). The local pinned Rust
run included actual Metal integration tests. See [final check run](checks-final/summary.json).
Formatting, strict workspace Clippy, 24 Python runner tests, explicit CPU reference
smoke and actual Metal smoke with exact mesh comparison passed. Earlier
[first](checks-first/summary.json) and [second](checks-second/summary.json) attempts
retain the Clippy findings that were corrected; they are not completed gates.

The [schema audit](schema-audit/report.json) validates 20 schemas, all 115 operation
contracts, and 267 example requests. The [final documentation link audit](documentation-links.json) is recorded
separately after these evidence links are written. The [source manifest](source-manifest.json)
binds the changed source, documentation and fixture inputs to this verification. The check, schema and acceptance
runs use the same release CLI hash:
`84e47dbc2b23e245d50ded1a5de314ea5ea40701fd2dafbc208b8d6296fe3215`.

Reproduction commands, run from the workspace root with fresh output paths:

```sh
python3 scripts/check.py gpu --out artifacts/local/shoulder-checks-new
python3 artifacts/shoulder-primitives/verify.py --out artifacts/local/shoulder-acceptance-new
python3 artifacts/shoulder-primitives/verify-schema.py --out artifacts/local/shoulder-schema-new
```

The schema driver requires `jsonschema`; this run used the existing
`/tmp/geometry-schema-venv/bin/python`. GLB validation used Node and the existing
`/tmp/geometry-gltf-check/node_modules/gltf-validator/index.js` via
[validate-glb.cjs](validate-glb.cjs). The pinned Rust toolchain is 1.98.1 and the
verification build uses `CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and lockfile
are unchanged. Preserve this retained evidence and use new ignored directories
for reruns.

Limits remain explicit: convex/trivalent variable-width bevel neighborhoods,
positive widths only, sampled blend-angle acceptance rather than analytic C1/G1
continuity, one complete open quad sheet per shell, equal even-count branch ports
and authored junction paths. The fixture is a coarse modeling acceptance asset,
not a fitted production robot assembly. No new native Blender comparison or GPU
scaling advantage is claimed.
