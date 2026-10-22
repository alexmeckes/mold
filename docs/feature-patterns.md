# Integrated feature patterns

`feature_pattern` repeats a local `profile_pocket`, `raised_profile` or open
`path_feature` edit on one existing planar support face. Each footprint modifies the
same closed body. All instances form one atomic operation and one final construction
recipe; an invalid placement publishes none of the earlier instances.

The direct operation is `Operation::FeaturePattern { face, params }`. Document
`SelectionOperation::FeaturePattern { params }` consumes exactly one face. Program
`Edit::FeaturePattern` uses the same parameter structure with scalar expressions in
anchors, tangents, profile/path dimensions, depths/heights and placement coordinates.
Through pockets use a direct `exit_face` ID, or a count-checked semantic `exit` target
in programs. See [programs](parameterized-modeling.md) and
[agent recovery](agent-guide.md#revisions-previews-and-recovery).

`params.feature` has a tagged `kind` (`pocket`, `raised_profile` or `path_feature`)
and the corresponding operation's `params`. `params.placement` selects one mode:

| Kind | Fields | Placement rule |
| --- | --- | --- |
| `linear` | `step: [x,y]`, `count` | Instance `i` translates by `i * step`; instance 0 uses the original anchor. |
| `radial` | `center: [x,y]`, `step_degrees`, `count` | Rotate the original anchor and tangent by `i * step_degrees` around `center`; the center is relative to the original anchor. |
| `explicit` | `offsets: [[x,y], ...]` | Translate once for each offset, preserving the original tangent. |

Coordinates use the support face's orthonormal anchor/tangent frame. Positive radial
angles rotate toward the frame's second tangent (normal crossed with first tangent).
Radial mode rotates the entire footprint, including its profile center or path points.
Finite radial steps are reduced modulo 360 degrees before trigonometry; cardinal
rotations preserve exact frame axes. Placement frame translation and rotation error
(including the footprint lever arm) must remain within `2e-6` times the smallest
generated feature edge, in addition to the underlying feature precision audits.
It does not connect, weld or deduplicate touching instances.

Placements are bounded to 1..32, and every underlying geometry, precision and resource
bound still applies to every intermediate and final mesh. In particular, the existing
16-hole limit on an ordinary polygon allows at most 16 disjoint footprints on one
support, minus any pre-existing holes; paired through cuts also consume exit-face
holes. Footprints must remain strictly inside the support and outside existing holes
and earlier footprints. Repeated zero offsets, overlap, boundary contact and an
out-of-bounds middle instance fail atomically. The base feature name requires 1..48
ASCII alphanumeric/`_.-` bytes; generated footprint names append `_instance_N`.
No bodies are copied, and component/surface-changing support choices are unsupported.

Each instance publishes its original feature roles as `instance_N.ROLE`, starting at
0. Aggregate `ROLE` outputs contain the deduplicated union across instances. For
example, a three-pad pattern produces `cap` (three faces), `instance_0.cap` (one face)
and `instance_2.walls` (four faces for a rectangle). Face, vertex and edge roles remain
available after all instances have been planned. Document names place entity prefixes
before the entire role: `pads.edges.instance_0.cap`, `pads.vertices.instance_0.cap`.
Provenance is composed back to the operation's original source, including faces made
before later instances. Materials, shading, UV0, optional UV1/colors, seams and crease
rules follow the underlying feature operation; no new attribute policy is introduced.

This document command uses a previously count-checked named support selection:

```json
{"command":"apply_to_selection","name":"support","operation":{"kind":"feature_pattern","params":{"feature":{"kind":"raised_profile","params":{"anchor":[-3,0,2],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[1,2]},"height":0.75,"name":"pads"}},"placement":{"kind":"linear","step":[3,0],"count":3}}},"output_prefix":"pads"}
```

Run the [complete reference session](examples/feature-patterns.jsonl) with
`cargo run --release -p mesh-cli -- run --reference < docs/examples/feature-patterns.jsonl`.
It resolves three cap faces and four edges of the first cap.

A 12×10×4 box with that upward support has signed volume 484.5 after the edit:
480 + 3 × 1 × 2 × 0.75. The analogous depth-1.25 blind pockets yield 472.5;
paired through cuts yield 456. These independent expectations, radial footprint
positions/rotation, attribute/provenance retention, private preview/replay,
parameter regeneration, later consumption of the first instance's output and native
reopening are covered by focused model/document tests. Actual GPU tests compare final
construction with the explicit reference executor; CPU planning is used for both.

For related contracts, see [integrated pads](raised-profiles.md),
[profile pockets](profile-pockets.md) and [open paths](path-features.md).
