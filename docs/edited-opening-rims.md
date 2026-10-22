# Edited polygonal opening rims

`edited_opening_rim` finishes an untrimmed named polygonal cap mouth after planar bore walls have been divided into complete quad bands. It also finishes the other end of a bore whose opposite mouth already has a chamfer or round rim. Each mouth may use a different profile, segment count and width. Existing `opening_rim` and `shaped_opening_rim` contracts are unchanged.

```json
{"kind":"edited_opening_rim","parameters":{"face":123,"hole":"port","width":0.4,"segments":4,"profile":"round","corners":"miter"}}
```

The selected cap and its named hole follow the shaped-rim polygon, miter, precision and source-size limits. The housing component must be closed. The bore must have complete matching planar quad bands with shared corner rails, parallel ring planes and strictly increasing axial depth, ending at one opposite cap with the same named hole. At most 128 bands are traversed. The selected end must begin with perpendicular straight walls. Applying the operation again to an already finished selected mouth rejects.

The requested width may consume several straight bands. Covered faces are removed, the first band extending strictly beyond the width is shortened, and all deeper faces and the opposite finished mouth retain their IDs, coordinates and corner attributes exactly. Width must leave positive straight-wall clearance before any opposite rim. Skewed rails, partial bands, nonplanar faces, touching ends and every invalid complete candidate reject atomically. Arbitrary triangulated bores and changes in sampled corner count are outside this contract.

Shortened wall and cap charts interpolate their own represented source triangles. Optional UV1/colors must cover the cap and every consumed source wall or none. New strips use independent perimeter/profile-distance UV0/UV1 charts and repeat selected cap edge colors across the profile. Generated edges are seams; swallowed subdivision seams are replaced by these explicitly generated seam charts. Surviving shortened rail seams follow their descendants. Protected creases incident to replaced endpoint vertices or any removed face reject; untouched creases are retained. Materials, shading, unrelated openings and untouched charts are retained.

Output roles are `faces`, `modified_faces` (cap and shortened surviving band), and `rim_faces` (polygon corner count times segments). Generated strips carry provenance from the cap and every consumed wall on their side. Native documents require `edited_opening_rims_v1`, appended after `profile_append_v1`, including operations retained in current content, history or request receipts.

The runnable [JSONL example](examples/edited-opening-rim.jsonl) uses `loop_cut` to divide a bore at depth 1.5 and 0.75, then rounds its two mouths with widths 1.0 and 0.4. A `loop_cut` seed is one axial bore rail, selected using a narrow `edge_bounds` query around a known polygon corner. The cap IDs survive both cuts and finishes; normal queries select either end. Author optional UV1/colors after legacy `loop_cut`, or use the explicitly attributed curved-quad operation where its declared-diagonal contract is appropriate.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-model --test edited_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document --test edited_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-document --lib edited_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-gpu --test edited_opening_rim
CARGO_PROFILE_RELEASE_LTO=off cargo test -p mesh-cli --test edited_opening_rim
```
