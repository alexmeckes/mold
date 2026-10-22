# Integrated pockets and panel seats — verification

Final modeling acceptance is recorded in [attempt03](verified/attempt03/report.json).
The [final full workspace run](verified/check03/summary.json) passed **632 tests,
zero failures and one existing ignored manual diagnostic** across 171 test groups.
Formatting, seven Python runner tests, strict workspace Clippy, release build,
reference smoke and actual GPU smoke all pass. [Source verification](verified/final-test-summary.json)
confirms 265 source-input hashes remained unchanged during the run. Optimization
remains paused.

The enclosure has 116 authoring vertices and 84 polygon faces. Assembly contains
three closed parts/instances and 228 triangles: a hollow body, supported cover and
gasket. The bottom opening exposes the modeled interior; this is not a sealed box.
Both original and resized hatch variants produce identical complete meshes on the
actual Apple M5 Pro / Metal GPU and the CPU reference executor. All faces retain
UV1 and colors. Failure atomicity, undo/redo, and native continuation pass.

The [independent geometry audit](verified/attempt03/independent-geometry-audit.json)
checks the status-slot footprint/depth, actual assembly transforms, hatch clearance,
support width, contact planes and analytic signed volumes. Maximum measured fit
error is 1.91e-7 and volume error is 1.50e-6. Maximum UV0 field error is 9.74e-7;
maximum UV1 field error is 3.67e-6, below this fixture's channel-relative 9.5e-6
threshold (2e-6 times original top-channel maximum 4.75). This does not imply a
universal error bound after arbitrarily long operation chains. The kernel separately
audits every generated sample against its f64 source field and rejects excessive
transfer residuals, including cancellation on a thin first source triangle.

The [GLB audit](verified/attempt03/independent-export-audit.json) verifies 684 corner
records, UV0/UV1/colors/material association, every source corner, triangle ownership
and winding, oriented face areas including holes, and independently reconstructed
split normals (maximum error 2.73e-8). Tangent frames are unit/orthogonal with valid
handedness; independent MikkTSpace conformance is outside this check.

Khronos glTF Validator 2.0.0-dev.3.10 reports zero errors and zero warnings on the
[assembled](verified/attempt03/housing.glb.validation.json) and
[exploded](verified/attempt03/housing-exploded.glb.validation.json) GLBs, with 13
informational messages each. The exploded export changes only cover/gasket instance
translations; [proof](verified/attempt03/exploded-proof.json) verifies identical
mesh/material buffers. [Godot 4.7 import](verified/attempt03/godot-import/report.json)
checks all three frames/mesh instances and 228 triangles, UV0/UV1/colors and materials.

## Scope and review fixes

Sol 6.1 agents implemented geometry, integration tests and contracts; root reviewed
and integrated the work. Review caught and fixed unrelated-edge seam changes,
incomplete body roles when a cut opens a nested cavity, spatial cap sampling,
hard part edges, represented fit/contact residuals, and cancellation-amplified
attribute transfer. No optimization or scaling claim is made.

The supported geometry is bounded planar entrance/exit faces, simple sampled
profiles and topology-preserving miter offsets. Non-affine rim fields, intervening
geometry, touching or collapsing offsets, insufficient thickness/support, and
unrepresentable samples reject atomically. Assembly establishes geometric contact;
it does not model fasteners, gasket compression, seals or a removal path.

`attempt01` is preliminary, before final spatial cap sampling/contact fixes.
`attempt02` includes those fixes and all export/import audits but predates the final
sample-residual guard. Its [audit review](verified/attempt02/audit-policy-review.json)
records the distinction between the initial absolute UV threshold and the final
channel-relative fixture threshold. `attempt03` uses the final guarded build.
`check01` caught an old discovery test that assumed rounded bevels would forever
be last in the catalog; membership/focused-discovery assertions replaced that
assumption. `check02` passed before the final precision guard. `check03` is the
final regression run. Retained attempts have not been overwritten.

## Files and inspection

- [Editable native document](verified/attempt03/document.json) and [resized document](verified/attempt03/resized-document.json.gz).
- [Assembled GLB](verified/attempt03/housing.glb), [exploded GLB](verified/attempt03/housing-exploded.glb) and [exploded viewer](verified/attempt03/housing-exploded-viewer.html).
- [Exploded inspection screenshot](verified/attempt03/exploded.png), captured from actual exported buffers.
- [Schema/request validation](verified/schema02/report.json): 19 schemas, 67 operation contracts, 124 focused schemas, 54 workflow requests and one executed documentation program.

Final release binary SHA-256:
`e446b046401dd14579b7f4373efb3221e39cfe2e7e21efe8dd115df19d3b98b8`.
The source inventory is [source-check03.json](verified/source-check03.json).

Large JSON protocol/checkpoint evidence is stored as deterministic gzip archives;
[the manifest](verified/archive-manifest.json) records raw/compressed hashes and
byte-for-byte decompression checks. Local originals remain available. On a fresh
checkout, `gzip -dk PATH.json.gz` restores a missing raw file without overwriting
an existing one. The verifier writes plain JSON in fresh attempts and the schema
auditor accepts either raw or compressed captured protocols. One trailing blank
line was removed from the audit helper after verification; [the formatting record](verified/helper-formatting.json)
confirms an identical Python AST and records both hashes.
