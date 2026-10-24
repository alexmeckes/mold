# Curved modeling acceptance

Implemented on `codex/curved-insets-quad-bevels`, based on `a4c6611`.
Sol 6.1 agents implemented geometry, document APIs, discovery metadata and focused
checks; the root agent reviewed the changes and ran the connected workflow,
visual/export inspection and workspace gate. Optimization remains paused.

## Implemented scope

- `inset_surface_region`: local tangent miters traced over source triangles on
  bounded concave/curved quad disks, interpolated-normal depth, fields and roles.
- `bevel_quad_chain`: two-sided valence-four collars, physical transverse-rail
  setbacks, authored f64 profiles, closed loops and tapered open-end fans.
- Direct Rust, named-selection, count-checked Scalar program and JSONL APIs,
  native capability `curved_modeling_tools_v1`, schemas and recovery coverage.
- Original finite-f64 and represented contact checks. Review added the missing
  original-f64 inset quad-fold check.
- Subdivision tries its preferred diagonal first and the alternative only when
  that child fails the same quad audit. Two tapered-tip children exposed the old
  fixed-diagonal limitation. Masks, positions, fields and provenance are unchanged;
  both-invalid diagonals and intersections still reject.

See [exact contracts and limits](../../docs/curved-modeling.md).

## Connected shoulder surface

Run from the root, choosing a new output directory:

```sh
python3 scripts/verify_curved_modeling.py --out artifacts/local/my-curved-modeling
```

The retained run used `artifacts/local/curved-modeling-workflow-4`.
[Summary](workflow-summary.json) records the release binary hash and both executors.
The source is a procedural six-quad grid bent through 160 degrees. An inset and
three-sample open rim bevel produce **32 cage faces: 28 quads and four triangles**;
one Catmull–Clark pass produces **124 quads, 139 vertices, 262 edges**.

Independent checks cover five cylindrical inset samples, polygon incidence and
opposite shared-edge orientation, connectivity, Euler characteristic one, finite
nondegenerate triangles, material/UV cardinality and original boundary positions
before subdivision. Parameter regeneration changes dimensions while preserving
construction connectivity. Preview, replay, undo/redo, native continuation and
late failure rollback pass. Failed plans may reserve allocator IDs; published
content, history, requests and revision remain exact.

CPU executor: `explicit-reference`. Actual adapter: **Apple M5 Pro / Metal**,
`wgpu recipe construction + CPU logical planning/validation`, without fallback.
Final, cage and subdivision mesh pairs match exactly. All three GLB pairs are
byte-identical; all six Khronos glTF Validator reports have zero errors/warnings.
The two informational messages per export concern optional unused fields.

[Final GPU viewer](gpu/viewer.html), [cage viewer](gpu/stages/cage.html),
[final screenshot](gpu/viewer.png), [cage screenshot](gpu/stages/cage.png).
Root inspected the final and cage views in the browser. The coarse open ends
retain concentrated topology and visible pinching. This is an **open modeling
surface**, not a closed solid or finished production armor asset. An additional
0.025-thickness quad-shell preview rejects at the existing f32 feature precision
bound around small tip faces; this rejection and exact rollback are tested.
No shell precision policy was weakened. No smooth-limit, GPU scaling or latency
claim follows from this workflow.

## Verification

Focused tests passed for concave planar area/coordinates, a 240-degree cylindrical
patch, UV0/UV1/colors, protected/outside geometry, closed and partial bevel collars,
physical bevel setbacks, precision and collision rejection, native guards,
regeneration and focused discovery. Actual GPU operation tests passed on Metal.

The final workspace gate, `python3 scripts/check.py gpu --out
artifacts/local/check-curved-modeling-2`, passed **1,498 Rust tests, zero failures
and one existing ignored manual diagnostic**, formatting, strict all-target
Clippy, **31 Python checks**, reference smoke and actual Metal smoke with exact
mesh agreement. See [gate summary](check/summary.json) and [test log](check/tests.log).
The pinned Rust 1.98.1 toolchain and Cargo.lock were used; the explicit verification
setting was `CARGO_PROFILE_RELEASE_LTO=off`. The gate binary hash matches the
connected workflow binary hash. Local documentation links and the six-request
JSONL example were checked; visual review and six GLB validations are described
above.
The initial gate stopped on two style-only Clippy warnings, which were fixed;
the successful gate is the subsequent fresh run. The first combined attempt
exposed the subdivision diagonal issue; the next exposed the optional thin-shell
precision limit. Final evidence uses the corrected subdivision and explicitly
records the bounded shell rejection.
