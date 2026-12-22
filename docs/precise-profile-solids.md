# Precise profile solids

Optimization is paused. This opt-in path constructs drafted, stepped and hollow
profile solids directly from authored f64 rings in a precise document. It avoids
an ordinary f32 profile boundary. Ordinary profile operations and their guards
remain unchanged. These constructors are separate from ordinary Scalar programs.

Enter a fresh precise document with `precise_begin` at ordinary revision zero.
Discover `precise_profile_solid` with `describe_operation`, then discover
`precise_apply` or `precise_prepare` with `describe_command` for the document
command envelope. The full `schema` includes source, station and feature types.
Run the [editable enclosure example](examples/precise-profile-solids.jsonl):

```sh
target/release/mesh-cli run --reference < docs/examples/precise-profile-solids.jsonl
```

The source contains an outer planar ring and named hole rings in authored XY
coordinates. Optional material, shading and corner colors belong to the source;
`uv1: true` requests generated secondary UV charts. Corner colors follow outer
ring order, followed by each hole in authored order. Winding normalizes to outer
counterclockwise and holes clockwise, with corner colors permuted to preserve
authored corner identity. Colors must be finite channels in `[0,1]`. Preserve these coordinates
and f64 parameters when serializing requests. Imported ordinary positions still
retain their earlier f32 precision boundary.

The direct document command `precise_profile_solid` takes `profile`, `params`
and an optional `output_prefix` inside `precise_apply` or `precise_prepare`.
Its parameter `kind` is one of:

- `draft`: positive `height` and signed `top_offset`.
- `stepped`: explicit `stations`, each with `height` and signed `offset`.
- `hollow`: `wall`, `floor` and explicit `stations`.

Offsets move XY supporting lines with correspondence-preserving physical miters.
`wall` is a horizontal XY offset between exterior and cavity boundaries; it is
not perpendicular thickness along a sloping wall. Equal-height stations represent
horizontal ledges; they add no volume. A hollow ledge must be narrower than the
wall, with valid material overlap. `floor` lies in `[0, first positive station
height)`. At zero floor, bottom annuli and top rims close wall volumes; a profile
with holes can yield separate wall components. Positive floor joins those walls
through the retained floor volume.

The bounds are 3–64 total corners, at most 16 named holes and 2–16 stations.
Each ring needs at least three corners. Hole names are unique, 1–64 ASCII letters,
digits or underscores. Stations start at `(height: 0, offset: 0)`, are distinct
and nondecreasing in height, and end at positive height; the first interval must
have positive height. Heights and absolute offsets are at most `1e6`; wall is
positive and at most `1e6`. Source/generated coordinates and final height must
fit the `1e8` feature-relative range. Feature size includes generated triangle
altitudes and boundary clearance. Per-coordinate recipe errors are limited to `2e-6` times the
smaller construction/global feature size. Resource and full-document validation
still apply to appended geometry.

Miters reject near-parallel adjacent directions with determinant magnitude below
`1e-8` and ratios above `1000`. Offsets preserve ring/corner counts; they do not
repair topology. Crossing, touching, reversed, collapsed, nested or invalidly
owned boundaries reject. These are bounded polygonal constructions, not general
curved-surface shelling. Failed construction leaves published content unchanged.

Caps triangulate the authored f64 domain using exact predicates. A valid cap with
`n` boundary corners and `h` holes has `n + 2h - 2` triangles; this differs from an
ordinary cap stored as one polygon with holes. Sides are quads with explicit
diagonals. Acceptance checks topology invariants and independent geometry rather
than reusing ordinary face counts.

Material and shading apply to all generated faces. Cap UV0 uses local XY relative
to the first normalized outer corner, checked after f32 conversion for finite,
nonzero, orientation-preserving triangle area. Side quads have unit UV charts.
Optional UV1 copies UV0. Generated edges have `seam: true`, `crease: 0`; unrelated
source topology, IDs and attributes remain exact. Source rings and colors remain
immutable in retained feature definitions before and after regeneration.

Face roles are `faces`, `top`, `bottom`, `outer_walls`, `hole_walls`,
`hole_walls.NAME`, `inner_walls`, `rim`, `floor` and `station_I` for generated
station intervals. Inapplicable roles can be empty. The hollow top is a `rim`,
while `floor` identifies cavity-floor caps. There are no constructor vertex/edge
roles. Consume these named outputs with count-checked targets instead of
predicting generated IDs.
Optional `profile.detail_roles: true` adds named station wall segments, rim rings
and sparse cap-triangle roles for [precise solid detailing](precise-solid-detailing.md).
Triangle names follow normalized source corner triples rather than geometry-dependent
emission order. Omit this flag to retain the historical constructor role contract.

For editable construction, define a [precise feature stack](precise-feature-stack.md)
whose operation is `profile_solid`. A constructor feature has `name` and
`operation`, with no face target. Its operation contains the immutable `profile`
and complete initial `params`. Edit the constructor with this nested command:

```json
{"command":"precise_feature_stack","action":{"action":"edit_profile_solid","name":"solid","params":{"kind":"hollow","wall":0.625,"floor":0.5,"stations":[{"height":0,"offset":0},{"height":3,"offset":0.25},{"height":3,"offset":0.625},{"height":4,"offset":0.625}]}}}
```

Edits replace complete parameters of the same kind. Changing the station count or
floor can change output topology; downstream count-checked targets must still
resolve or the entire edit rejects. They regenerate from the
immutable precise source; they do not accumulate offsets or mutate the authored
profile. A live stack accepts its parameter edits as modeling commands. Use the
explicit precise preview, commit/discard, replay, undo/redo and save/load APIs for
recovery. Inspect retained parameters with `precise_inspect_features`.

The [acceptance driver](../scripts/verify_precise_profile_solids.py) reads the
original [enclosure manifest](examples/profile-solid-construction/manifest.json)
and [combined-controls manifest](examples/profile-solid-construction/controls-manifest.json)
and verifies their fixture hashes before and after execution:

```sh
python3 scripts/verify_precise_profile_solids.py --mode both --out artifacts/local/my-precise-profile-solids
```

It uses the original independent supporting-line intersections, affine section
area integral and `2e-6` position/volume gates unchanged. The combined edit changes
only wall `0.5 → 0.625`, final height `3.5 → 4` and lower draft
`0.375 → 0.25`, then returns all three to baseline in the same stack. The expected
changed volume is `171.6875`. Draft, stepped and wall-only hollow controls run
separately through the same recovery checks.

Each stage checks closed oriented edge incidence, connected vertex fans, one
component, Euler characteristic zero, corner fields and named roles. Preview
privacy, discarded-token rejection, invalid-edit atomicity, request replay,
undo/redo, saved changed-state reopening and continued baseline regeneration
are separate assertions. Final baseline geometry, attributes and output membership
must match exactly despite regenerated IDs.

Actual GPU/reference mesh, attribute, output, immutable-source, request and GLB
agreement is checked separately from the independent geometry oracle. Reference
execution alone does not establish GPU acceptance. The export check independently
decodes serialized positions and node transforms, checks the original position
tolerance and oriented topology, and reports exported volume error separately.
The frozen volume acceptance gate applies to the precise mesh; f32 GLB position
quantization can add volume error. See the [export precision contract](precise-surface-solids.md#explicit-game-export).

The driver writes new evidence only under a fresh output directory. Passing
implementation tests or a reference run does not by itself supersede the original
ordinary-f32 failure reports. Exact executed reports establish workflow acceptance;
no performance, visual or cross-backend portability claim follows.

## Retained acceptance

The reviewed workflow (`artifacts/precise-profile-solids/README.md`, archived) passes all
four cases on CPU reference and Apple M5 Pro / Metal, across 24 stages. The original
combined edit has volume error `5.684341886080802e-14` and maximum point error
`8.881784197001252e-16`, under the unchanged `2e-6` gates. Every baseline return,
recovery check and paired mesh/output/source/GLB comparison passes. Decoded export
positions pass; exported f32 volume error remains a separate diagnostic in the
exact reports (`artifacts/precise-profile-solids/workflow/summary.json`, archived).
