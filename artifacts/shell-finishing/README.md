# Shell, rim, hollow conduit and curved repetition acceptance

Run from repository root:

```sh
python3 artifacts/shell-finishing/build-fixtures.py
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/shell-finishing/verify.py --out artifacts/shell-finishing/verified/<fresh-attempt>
```

The generator reuses the earlier curved-surface shoulder authoring conventions while writing only to this directory. The body retains the recessed panel and two cut vent apertures, then receives a 0.02-thick closed shell with 0.005-wide, three-segment rounded rims around its outer boundary and vent boundaries. The two-span conduit has an actual named rectangular bore. Seven closed fasteners follow equal distances on an explicitly sampled border matching the actual source-grid facets, with center height 0.012 above the shell so each head seats through its surface; width parameter replay moves the rail with the shoulder. Four separately authored components assemble through explicit pivots.

The verifier compares real GPU and reference evaluation using the existing 2e-6 position/UV tolerance and exact remaining mesh fields. It checks closed boundary incidence, represented self-intersections, front/back thickness rays, two open vent rays, a conduit cap-center ray compared with an annular-material ray, fastener component centers against sampled-polyline arclength positions, independent head/shell contact checks using actual shell triangles at both parameter settings, preservation of source face/UV0/UV1/color values, complete authored attributes, parameter replay, atomic rejection, undo/redo and native save/reopen/continued editing. It exports a new assembled GLB and geometric expectations for independent Godot validation. `verify-cap-contact.py <evidence-directory>` independently checks all six outer and four bore-loop vertices at both conduit end caps against actual uncut shoulder grid facets, at both parameter settings (40 sampled contacts). This checks represented cap vertices, without asserting contact throughout a continuous swept surface.

UV0 remains explicitly authored; routed/repeated parts receive planar UV1. This fixture makes no overlap-free atlas or texel-density claim. Curve repetition follows the represented polyline, and conduit wall dimensions are defined at sampled cross-sections. Components are disjoint in authoring space and positioned for presentation by assembly frames; fastener heads intentionally overlap the shell at their seats. This is not a Boolean-unioned watertight armor assembly. Per-part closedness is checked before assembly.

After the final CLI build, `python3 artifacts/shell-finishing/verify-final-binary.py` performs a fresh GPU and reference default replay, requires exact equality of every mesh field against the corresponding accepted backend snapshot, and requires byte-identical assembled GLB export. It writes separate `verified/final-binary-identity` evidence and fresh GPU capabilities; accepted `attempt02` files remain untouched.

See [verification results](verification.md) for the completed run and its measured limits.
