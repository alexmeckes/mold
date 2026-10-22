# Finished-asset editing verification

Three Sol 6.1 agents implemented isolated vertical slices; the orchestrator
integrated the API/native migrations, reviewed geometry and attribute contracts,
and tested the robot forearm. Optimization remained paused.

## Forearm workflow

The [GPU/reference workflow](verified/attempt06/report.json) passes with 414 source
vertices, 378 logical faces, [48 genuinely warped support quads](verified/attempt06/support-surface-proof.json), three reusable meshes
and four assembled instances totaling 896 triangles. Six rigid fasteners reproject
at widths 2.4 and 2.5, while recess depth changes from 0.025 to 0.03. The cover has
inward thickness 0.025 and 0.004-wide, three-segment rounded rims. Each cuff has four
concave longitudinal opening corners with 0.045 tangent travel and four segments.

GPU/reference maximum position difference is `2.980232238769531e-7`; UV0 and UV1
maxima are both `1.1175870895385742e-7`. The existing tolerance remains `2e-6`, and
all other mesh fields match exactly. No GPU fallback is used.

[Default contacts](verified/attempt06/contacts-gpu-default.json) and
[resized contacts](verified/attempt06/contacts-gpu-resized.json) independently
reconstruct hit triangles and verify oriented normals, ray positions, all six
matched bottom anchors and rigid footprint plane distances. Both backends are
checked at both widths: 24 contacts total. Requested underside clearance is
0.008 model units. This is clearance relative to each represented hit plane;
whole authoring-mesh intersection rejection separately checks nonpenetration.
It is not continuous footprint conformance or a welded mount.

[Channel checks](verified/attempt06/channel-proof.json) compare each copied head's
UV0/UV1/color/shading/diagonal signature multiset with the source at both widths.
The default target and cuff retain their source vertices, faces and corner channels
exactly across attachment. Every final face has UV1 and colors. The verifier also
checks closed parts, an open cuff bore, a missed attachment's atomic rejection,
parameter failure, undo/redo, save/reopen and continued parameter replay.

## Export and visual review

[Khronos validation](verified/attempt06/forearm.glb.validation.json) reports **zero
errors, zero warnings**, with 17 informational notices. [Actual Godot 4.7 import](verified/godot-forearm/report.json)
passes all four instances and 896 triangles, transformed bounds, material names,
finite UV/color channels and normal/tangent frames.

The [independent binary audit](verified/attempt06/independent-export-audit.json)
checks 2,400 exported corner records across three unique meshes against the source
positions and associated UV0/UV1/colors after f32 packing, material parameters,
triangle counts and shading frames. Both UV channels have no collapsed exported
triangles. No overlap-free atlas or uniform-density claim is made.

The orchestrator inspected [isometric](verified/attempt06/isometric.png),
[front](verified/attempt05/front.png) and [top](verified/attempt05/top.png) views of
actual GLB buffers. The [byte-identity check](verified/attempt06/prior-export-identity.json)
confirms the final rerun matches the inspected and Godot-imported asset exactly. The [viewer](verified/attempt06/forearm-viewer.html) colors
material groups for geometry inspection; it is not a PBR beauty render.

## Source and API checks

The [full workspace suite](verified/source-checks/report.json) passes **476 tests,
zero failures, one existing ignored manual GPU diagnostic**. Strict Clippy and
formatting pass. The [API audit](verified/schema-final2/report.json)
passes all 18 schemas, 56 operation contracts, 36 game contracts and 45 recorded or
documented requests.
Strict workspace Clippy passes after two test-only style corrections; no production
code changed after the accepted fixture binary was built. Both affected test targets
were rerun successfully after those style edits (one attachment and four quad tests). Legacy shell-finishing
[checkpoint loading](verified/legacy-reopen/report.json) passes separately from the native migration unit tests.

## Scope and rejected fixture attempts

Curved cuts explicitly reprofile triangle interiors. Prismatic bevels support
endpoint-disjoint straight neighborhoods with perpendicular caps; connected edge
chains and arbitrary corner blends remain unsupported. Attachments use explicit
samples and rigid frames. See [API contracts](../../docs/finished-asset-editing.md).

Attempts 01–04 retain rejected authoring evidence: an incorrect edge-output role,
a projected panel with edges too short for the requested recess, legacy profile
construction after attribute authoring, and a detail source positioned too far
from its size-relative f32 precision budget. The accepted fixture uses a complete
central quad region, constructs the cuff first, and authors the reusable detail
near the origin. Geometry tolerances and validators were not loosened.

Attempt05 passed geometry/export checks, but review found its attempted miss edit
was blocked by the live-program guard before projection. Attempt06 replaces the
program and requires the specific projection-miss diagnostic; the existing
document and revision must stay unchanged.
