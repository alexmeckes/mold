# Complete rectangular opening rims

`opening_rim` trims the complete cap-to-bore perimeter of a rectangular opening. Its strips share every corner vertex and join as miters. A round profile has a circular cross-section on each straight side; the corner join is a miter, not a spherical or rolling-ball blend. This operation edits the mouth of an aperture, rather than rounding longitudinal bore corners.

The bounded first version accepts one planar rectangular cap with exactly one named rectangular hole, aligned with its outer rectangle, four full rectangular perpendicular bore walls of uniform depth, and an opposite cap containing the same named hole. Arbitrary rigid orientation is supported. Width must leave strict clearance from the outside cap boundary and must be less than the bore depth. Subdivided walls, extra hole boundaries on the selected cap, nonrectangular openings, oblique bores, incident protected creases, and unsupported topology reject atomically. Source budget is 8192 vertices and faces. Construction audits every new f32 coordinate against its local f64 construction with error at most 1e-5 of width; unresolved tiny widths or distant origins reject. Seams are accepted; a shortened bore edge inherits its seam policy.

Direct operation:

```json
{"kind":"opening_rim","parameters":{"face":123,"hole":"opening","width":0.06,"segments":4,"profile":"round"}}
```

Selection and program edits target exactly one cap face. They omit `face` and the `parameters` wrapper, placing `hole`, `width`, `segments`, and `profile` directly beside `kind`. Program `width` accepts a scalar parameter reference. Round profiles accept 1..16 segments. Chamfers use `"profile":"chamfer","segments":1`. Width is both the outward mouth offset on each straight side and the depth into the bore. The untrimmed rectangular bore below that depth and the opposite aperture remain unchanged. The mouth grows by twice the width in each direction. Circular samples are joined by planar quads. The four corner miters are shared all the way from cap to bore, with no omitted corner patches.

Existing cap and wall face IDs, material and shading survive. Retained moved corners interpolate the represented source triangles independently in each face's UV0, UV1 and color chart. Unmoved corners retain exact channel values. Optional UV1 and colors must each be present on all five affected source faces or absent on all five. Generated rim strips inherit the selected cap's material and shading, receive explicit UV0 perimeter-distance/profile-arclength charts and the same fresh UV1 charts when UV1 exists; colors duplicate each original cap-hole edge's endpoint colors through the profile. These are the original cap-hole colors, not the interpolated colors at the enlarged mouth. A color discontinuity against the moved cap boundary is intentional and marked by the chart seam. Generated chart edges are explicit seams. Remote faces and surviving remote edge IDs/policies remain unchanged. Rejection publishes no geometry or attributes.

Output roles are `faces`, `modified_faces` (cap plus four bore walls), and `rim_faces` (four times the segment count). Provenance records the cap and owning bore wall for each strip. Plans run through the existing GPU position/UV0 recipe executor; retained CPU-authored optional channels are published only after validation of the actual device result. Native state advertises `opening_rims_v1`. Clean older states migrate; older capability sets containing this operation in current content, history, programs, selections or retained request receipts reject. Parameter regeneration allocates fresh IDs; use named outputs or count-checked queries. Replay, undo/redo and native reopen follow the standard document transaction semantics.

[The runnable JSON-lines example](examples/opening-rim.jsonl) creates a 4 by 2 by 0.3 cosmetic housing with a 2.8 by 0.9 through aperture and a 0.06 round mouth. Its selected top cap is at z=0.3. The parameter range leaves positive wall and bore clearance. This is suitable as an isolated cosmetic port on a fictional game prop; it contains no functional internal mechanism.

Validation: model tests independently integrate the represented polygonal cross-sections to check signed volume removal, check the circular radius at all four miters, require two incident faces per edge, and retain the far aperture. Varying UV0/UV1/colors exercise source-chart interpolation. Document tests cover parameter replay, failed updates, undo/redo and native reopen; native capability tests cover current state, history and abandoned receipts. A real `GpuModelExecutor` test materializes chamfer and 4/16-segment round profiles and compares the entire mesh with the reference evaluation.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-model --test opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document --test opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document opening_rim --lib
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-gpu --test opening_rim
```
