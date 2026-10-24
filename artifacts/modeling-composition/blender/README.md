# Native Blender composition comparison

Recorded October 24, 2026 on `codex/modeling-composition`, baseline
`9d82740308cdab540a8588e444968a41f3bebd41` plus the modeling-composition working
changes. This is geometry and field evidence, not a performance comparison.
Optimization remains paused.

The executed command was:

```sh
python3 scripts/blender_composition_compare.py --out artifacts/local/modeling-composition-blender-final
```

The driver launched real **Blender 5.1.1** background processes and both kernel
executors. The actual GPU was **Apple M5 Pro / Metal**; reference execution was
explicitly selected, never a fallback. The workspace package version is `0.1.0`;
`mesh-cli` has no `--version` command. The exact executed release CLI SHA-256 is
`389f54bf924c1cbbb4f93e4117cb27ea2d3cd56f7e03ddda62365f76a76e9b76`.
It was built with the pinned Rust 1.98.1 toolchain, committed Cargo.lock, and
`CARGO_PROFILE_RELEASE_LTO=off`. See `summary.json` for the source and binary hashes
checked before and after the original run, and each comparison for its native
Blender invocation.

## Result and scope

Six cases use scale factors **0.5, 1 and 2**, each with **0- and 90-degree source
orientation**. Each case executes the same cut → bevel → directional shell → bend
→ finite subdivision intent. All 36 compared native/kernel stage pairs have
matching oriented quad topology and cage coordinates within the fixed `2e-6`
coordinate tolerance. Maximum observed position difference is
**4.76837158203125e-7**. All 36 normalized CPU/Metal stage records match exactly.
A separate post-run audit checks all **42 complete raw PolyMesh pairs**, including
the noncompared full bevel stage: JSON metadata, entity IDs, next_id and serialized
bytes match exactly. See `raw-mesh-audit.json`.

Independent checks require finite coordinates, one connected component, consistent
winding, no orphan/loose geometry, expected counts and dimensions, analytic bevel
shoulder/center witnesses, and every paired directional thickness sample. The
closed shell has 40 vertices, 76 edges and 38 quads, Euler characteristic two, and
positive signed volume `8*scale²*(0.0625*scale)`. One finite subdivision pass gives
154 vertices, 304 edges and 152 quads, still closed and oriented with positive
signed volume. These are bounded fixture checks, not general modeling success.

## Deliberate policy differences

- **Ends are excluded equally.** Native BMesh bevel has 20 full quads/30 vertices;
  the kernel's quad-transition end policy has 18 quads/26 vertices. Both pipelines
  explicitly delete every face extending outside `abs(local_y) <= 2*scale`, removing
  eight native or six kernel faces. The compared interior is then the same
  12-quadrilateral/20-vertex sheet. Full end topology is retained as diagnostic data
  and is not claimed equivalent.
- **Directional thickness is explicit.** Native construction uses real
  `bmesh.ops.extrude_face_region(use_keep_orig=True)` and native vertex translations,
  centered along +Z. It is compared with `directional_quad_shell`. This does not
  establish equivalence to normal-thickness Solidify.
- **Native bend and finite subdivision are actual modifiers.** Blender SimpleDeform
  BEND about Y uses the opposite angle sign and its source-Z extent normalization
  to match the authored kernel curvature of 20 degrees over `2*scale`, with origin
  Z `-0.5*scale`. Native Subsurf explicitly sets `use_limit_surface=False` to compare
  one finite Catmull–Clark pass. Blender's default limit projection would be a
  different sampling policy and did not match the finite result.
- **Fields are classified, not asserted universally equivalent.** Source, cut,
  trimmed bevel, shell, bend and subdivision have respectively
  `0,0,6,26,26,144` UV0-different faces and `0,0,17,68,68,136` seam-different edges.
  These counts are pinned; all seam changes are native false/kernel true.
  Constant RGBA, material zero, flat shading and zero creases match at every stage.
  UV1 is absent in both pipelines. This does not test arbitrary color gradients,
  UV1, materials or authored creases.
- **Derived triangle diagonals differ after bevel.** The comparison establishes
  cage positions and oriented quad incidence. Warped quads with different derived
  diagonals need not represent identical triangulated or continuous surfaces.
  Every stage records this distinction explicitly.

## Retained files and review

Each case contains the exact fixture, per-stage comparison, native invocation log,
editable `native/native.blend` with native modifiers, and native stage records.
Reference/Metal protocol logs and complete raw meshes are gzip-compressed without
changing their decompressed bytes. Source OBJ and stderr logs are retained.
`manifest.sha256.json` hashes every retained file except itself.

`executed_sources/` preserves the exact driver, worker and shared helpers used by
the recorded run. During subsequent review, the current driver gained complete raw
PolyMesh equality, finite-coordinate/connectivity and seam-direction assertions.
The original report's input hashes were not rewritten. All retained data passes
these stronger assertions without rerunning either modeling pipeline; see
`post-run-review.json`. `reviewed_sources/` snapshots the strengthened driver and
its tests. No credentials, environment dumps or user scenes were read or retained;
Blender ran with factory startup in isolated background processes and saved new
files only.

Focused acceptance-boundary checks:

```sh
python3 -m unittest discover -s scripts -p test_blender_composition_compare.py
```

All **13 Python tests pass**; the retained log covers winding, closure, positive
volume, loose/orphan/disconnected geometry, nonfinite values, field classification,
fixture scale/orientation and metadata-only CPU/GPU divergence. To repeat native
execution, use the current driver with a fresh directory under `artifacts/local/`;
existing destinations are refused. Do not rerun over this retained evidence.
