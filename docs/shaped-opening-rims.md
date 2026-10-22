# Sampled polygon opening rims

`shaped_opening_rim` finishes one complete named cap-to-bore mouth, including sampled circles, slots, convex polygons and bounded simple concave polygons. Other named openings can share the same cap. Run successive operations for different holes; the cap retains its ID and each operation preserves unrelated opening corners and walls. The older `opening_rim` retains its one-rectangle contract.

```json
{"kind":"shaped_opening_rim","parameters":{"face":123,"hole":"access","width":0.1,"segments":4,"profile":"round","corners":"miter"}}
```

Selection and program forms omit `face`, resolving exactly one selected cap. Program `width` supports bounded scalar parameters. `corners` is required and accepts only `miter`. `profile` accepts `chamfer` with exactly one segment, or `round` with 1–16 segments. A round side has a sampled circular cross-section. Corners share exact vertex IDs and form straight miters; no spherical corner blending or remeshing of the sampled input is implied.

The selected hole has 3–64 corners. Its cap has at most 16 holes and 1024 total corners. The source has at most 8192 vertices and faces. The cap and full quad bore walls must form a closed prismatic neighborhood: planar cap, walls perpendicular to it, uniform depth strictly greater than width, and an opposite cap boundary carrying the same named hole. Cap outer and hole loops may be simple concave polygons. Neighboring edges must be resolved and noncollinear, and miter reach must be at most 64 times width. Protected creases touching selected mouth vertices reject. An already finished mouth cannot be finished a second time. Finishing both mouths of the same bore is outside this initial full-wall contract.

The planner rejects disappearing or reversed offset edges. Complete candidate validation checks represented polygon boundaries and exact represented-triangle intersections across the full document, including neighboring holes, existing rims and the outer boundary. The offset checks alone do not establish a guarantee for a continuous analytic curve, a rolling blend, or a topology-changing offset. Offsets that close a concave notch or contact another rim reject atomically. Local f64 calculations support rotated caps. Bore alignment and corner-resolution tolerances scale with the selected opening, so a large cap cannot hide skewed small bore walls; each constructed coordinate must round to f32 within `width * 1e-5`, so unresolved far-origin edits reject.

Retained cap and wall charts interpolate their own represented source triangles. New UV0/UV1 strip charts use source perimeter distance and sampled profile distance. New colors duplicate the selected cap edge's corner colors. Retained colors normalize nonnegative triangle weights in f64 and keep each component within its source triangle range, preserving opaque alpha without overflow; legacy `opening_rim` arithmetic is unchanged. Optional UV1 and colors must cover every touched source chart or none. Shading, materials, source seam descendants, unrelated faces, unrelated optional channels and untouched opening IDs are preserved. Generated rim edges are seams.

Output roles are `faces`, `modified_faces` (cap and selected bore walls), and `rim_faces` (selected corner count times segment count). Each new strip records provenance from the cap and its bore wall. The standard GPU recipe executor materializes positions and UV0, with explicit optional channels validated before publication. Native documents advertise `shaped_opening_rims_v1`. Older clean states migrate; new operations stored in current programs, history, selections or retained request receipts require that capability. Parameter replay, request idempotence, undo/redo and native reopen use ordinary document transaction rules.

The runnable [multi-port JSONL example](examples/shaped-opening-rim.jsonl) finishes a sampled slot and concave access opening on one cap. Verification commands:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-model --test shaped_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document --test shaped_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document shaped_opening_rim --lib
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-gpu --test shaped_opening_rim
```

Tests include an independent polygon-area integral for removed volume, shared corner incidence, sampled circle/slot and concave loops, sequential neighboring rims and collision rejection, retained varying attributes, second-hole color ownership, rotated caps, far-origin precision rejection, program/selection routing, native capability ledgers, undo/redo and actual GPU parity.
