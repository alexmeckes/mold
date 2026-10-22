# Rounded connected bevel verification

[Accepted attempt 09](verified/attempt09/report.json) passes on actual **Apple M5
Pro / Metal** GPU recipe construction and explicit CPU reference execution.
The complete meshes, positions, UV0, UV1 and remaining fields match exactly before
and after parameter changes, including the attributed probe. The fixture has
**742 authoring vertices, 1,041 faces, three reusable parts, six instances and
1,520 instanced triangles**. Optimization remains paused.

The [reproduction guide](README.md) requires fresh output directories. Recorded
[inputs](verified/attempt09/inputs.json), [capabilities](verified/attempt09/capabilities.json)
and [session evidence](verified/attempt09/sessions/) identify the actual executors
and source hashes. Failed width and parameter edits preserve the full mesh,
revision, program, selections, outputs and inspectable history on both backends.
Undo/redo, native reopening and further parameter regeneration pass with canonical
topology, edge metadata and channels preserved.

## Frozen core checks

The [final workspace check](verified/check03/summary.json) passed **601 tests,
zero failures and one existing ignored manual diagnostic** across 166 test groups.
Formatting, strict workspace Clippy, seven check-runner unit tests, reference
protocol smoke and actual GPU smoke passed. The GPU/reference smoke meshes match
exactly. These checks used `CARGO_PROFILE_RELEASE_LTO=off` and the pinned Rust
1.98.1 toolchain with `Cargo.lock`.

The frozen release CLI SHA-256 is
`681f15a69327c0186b9e1b57a5ea1161ad1838dc587c8970d62880efd1e220dc`.
The [source check](verified/source-check03.json) records the implementation hashes;
all 266 recorded files remained unchanged after the run. Geometry is planned on
the CPU, constructed through the configured recipe executor and validated on the
CPU before publication. No performance or cross-backend portability claim follows
from these checks.

## API discovery and evidence packaging

The [final schema audit](verified/schema02/report.json) passes all 19 schemas,
65 operation contracts, 120 focused discovery schemas, 98 captured workflow
requests and both documented JSON examples. The final
[documentation check](verified/documentation-final03.json) verifies local links
after adding this record. The [core review](verified/core-review.json) records
the unchanged source/binary check and independent geometry regression coverage.

Seven large JSON records are stored as deterministic, lossless gzip archives.
The [archive manifest](verified/archive-manifest.json) records raw and compressed
hashes; every archive was decompressed and compared byte-for-byte with its retained
local original. This stores 198,609,972 raw bytes in 9,419,148 archived bytes.
The schema audit reads archived protocol evidence directly. See the
[reproduction guide](README.md) for restoring a missing plain JSON checkpoint.

## What acceptance measures

The editable program builds a housing with an angled shoulder and side grip
recess, a cavity .55 units deep, a removable vented service plate and four reused
standoffs. The plate is smaller than the cavity mouth and does not seal it. The
support instances contact the cavity floor and plate underside. Region tools run
before optional channel authoring, as required by their existing contract.

A separate attributed probe assigns affine UV1 and distinct cap colors/materials
before the same 27-edge rounded operation. Independent checks derive signed
circular stations from original face normals and width at both strip ends,
recover retained affine UV0/UV1, verify retained and generated colors, and check
generated chart/material/shading policy against declared ancestry. Model
`attributed_oblique` reference tests additionally cover nonuniform source corner
fields; probe GPU/reference comparison covers the resulting complete mesh.

The final assembly audit independently checks original globally supporting
planes, cavity offset and volume, actual instance frames, plate clearance and
support contacts. The GLB audit checks actual corner associations, triangle
ownership/winding, per-face oriented area including holes, PBR factors and
independently reconstructed split normals. Tangents are checked for orthonormal
frame validity, without claiming an independent MikkTSpace oracle. Final GLB
channels are authored after cavity construction; they complement the separate
pre-rounded attribute-transfer probe.


## Independent workflow measurements

The [geometry audit](verified/attempt09/independent-geometry-audit.json) checks 27
source edges and 135 circular stations per backend/variant, each with matches at
two distinct axial end sections. Across default/resized GPU/reference cases,
maximum circle-station error is **1.32e-7** and maximum supporting-plane residual
is **8.43e-8**. Retained UV0/UV1 affine-field errors are **1.36e-7 / 2.30e-7**.
All 3,216 generated patch cases satisfy their chart/color/material/shading policy.

| Measurement | Default | Resized |
| --- | ---: | ---: |
| Bevel tangent setback | .065 | .08 |
| Housing scale / depth | 1 / .8 | 1.1 / 1 |
| Cavity floor Z | .25 | .45 |
| Minimum service-plate wall clearance | .226053 | .482500 |
| Service-plate floor clearance | .45 | .45 |
| Housing signed volume | 7.042027 | 14.032720 |
| Independent cavity volume residual | 2.41e-7 | 2.91e-7 |

Actual resolved instance frames are checked against the literal placements.
The four standoffs contact the cavity floor and plate underside; maximum contact
residuals are **1.79e-8 / 2.98e-8**. Their footprints lie inside the actual cavity
and plate boundary, clear of the actual lower opening mouths. Complete-component
checks prevent semantic part targets from silently omitting geometry.

## Export, import and visual evidence

The [GLB audit](verified/attempt09/independent-export-audit.json) checks 4,452 actual
corner records across 1,484 unique mesh triangles (1,520 after instancing). Position,
material, UV0, UV1 and color associations match source corners after f32 conversion.
Every triangle belongs to one source face, follows its winding and contributes the
correct oriented area, including holes; maximum area-vector error is zero.
Independently reconstructed split normals differ by at most **4.25e-8**. Tangent
checks cover orthonormal frame validity and an allowed handedness value of ±1.

Khronos glTF Validator **2.0.0-dev.3.10** reports **zero errors and zero warnings**
for both [canonical](verified/attempt09/housing.glb.validation.json) and
[exploded](verified/attempt09/housing-exploded.glb.validation.json) exports; each has
19 informational notes. The [validator log](verified/attempt09/khronos-validation.log)
records exact exported hashes. Actual [Godot 4.7 stable import](verified/godot-housing-attempt09/report.json)
passes six frames/mesh instances and 1,520 triangles, with no failures. The
[imported copy hash](verified/godot-housing-attempt09/source-hash.json) matches the
canonical GLB.

The [visual review](verified/attempt09/visual-review.json) accepts the assembled,
exploded and underside views of actual exported geometry. The
[exploded proof](verified/attempt09/exploded-proof.json) preserves every mesh,
material and binary buffer; only the plate's instance translation changes.
Inspection colors identify material groups; this is geometry inspection rather
than a textured beauty render.

![Assembled equipment housing](verified/attempt09/assembled.png)

![Exploded service plate and standoffs](verified/attempt09/exploded.png)

![Housing underside](verified/attempt09/underside.png)

## Review and recovery history

The initial wide miter-fan junction shape was [rejected visually](verified/corner-review/)
although its represented mesh passed geometry checks. It was replaced by sampled
radial patches, with compatible convex three-way corners sampled on spheres. The
[second corner review](verified/corner-review02/) accepted the revised shape.
General transitions do not promise rolling-ball geometry or tangent continuity.

A skew two-edge termination exposed the requirement for an exactly collinear
represented split point on retained edges. The implementation now searches bounded
dyadic parameters and audits the represented split against its explicit error
bound. A later complete housing run exposed generalized radial junctions beyond
globally supporting top/bottom planes. A conservative radial cap now constrains
junction interiors by these planes, with a dedicated housing regression. Circular
strip boundaries and compatible spherical corners remain unchanged.

The preliminary attempts remain retained:

- [Attempt 01](verified/attempt01/report.json): narrow non-dyadic sampled slots at
  large authoring coordinates failed the radius-relative profile audit.
- [Attempt 02](verified/attempt02/report.json): post-rounded Boolean cavity
  construction exceeded its existing exact-clipping work budget. The fixture now
  uses a named retained cap, region inset and inward region extrusion.
- [Attempt 03](verified/attempt03/report.json): a spatial top-cap target also
  selected near-tangent strip faces. The fixture now uses the named extrusion cap.
- [Attempt 04](verified/attempt04/report.json): a .025 inset failed its existing
  distance-relative f32 precision audit. A .0625 inset is representable.
- [Attempt 05](verified/attempt05/report.json): a narrow opening rim at x=8.75
  failed its existing width-relative f32 audit. The independent plate blank now
  uses local authoring coordinates around x=5.5.
- [Attempt 06](verified/attempt06/report.json) and its
  [diagnosis](verified/attempt06/failure-explanation.json): the original spatial
  part target omitted radial corner overshoot; the complete authoring mesh was
  closed, while the extracted housing part was incomplete. The geometric
  supporting-plane issue was subsequently fixed rather than accepted.
- [Attempt 07](verified/attempt07/report.json): an earlier rounding output did not
  include newly generated region walls. The final housing uses its unique
  material target; acceptance independently requires the result to equal its
  complete connected face component.
- [Attempt 08](verified/attempt08/report.json): the first program requests exceeded
  the unchanged 120-second response deadline while the full workspace suite was
  compiling concurrently. No geometric rejection was observed; busy children
  were killed after the bounded shutdown deadline. Inputs were preserved for an
  uncontended retry.

The initial workspace check runs were deliberately interrupted to review revised
source and visual shape, rather than recorded as failing geometry tests. The
[final legacy reopen](verified/legacy-reopen-final.json) preserves the historical
checkpoint mesh exactly on the frozen binary.
