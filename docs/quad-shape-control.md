# Local quad shape control

These bounded tools redirect local cage flow, add support detail and improve a
finite subdivision sample objective. Optimization remains paused. Rust plans and
validates topology/positions on the CPU; the configured executor constructs the
explicit candidate. No automatic anatomy inference or general quad remeshing is
provided.

| Task | Operation and contract |
| --- | --- |
| Move the same supported 3/5 pole pair through an authored corridor | [Atomic pole routes](quad-pole-route.md): `quad_pole_route`, two to sixteen explicit rotations, fixed source positions, one final publication and an original-to-final represented-surface bound. |
| Add a longer local support row | [Generated support strips](quad-support-rows.md#generate-a-longer-row): `solved_quad_strip_insert`, three to sixteen source strip faces, generated connectivity and fixed-boundary harmonic placement. |
| Vary physical spacing while retaining landmarks | [Row profiles](quad-support-rows.md#profile-spacing-along-an-existing-row): `profile_quad_row`, explicit rails, a physical distance profile, source-arclength taper and pinned endpoints/interior landmarks. |
| Fair a bounded subdivision cage patch | [Finite subdivision fairing](subdivision-patch-fairing.md): `subdivision_patch_fair`, fixed topology/boundary/pins, a displacement bound and measured improvement on one-pass Catmull–Clark samples. |

Use named outputs and count-checked targets after every topology edit. Routes
publish the final pole pair/path; insertion publishes the new `edges.row` and
`vertices.row`; profiles publish moved/pinned vertices. Fairing can then consume
an explicitly selected quad disk and independently resolved pins. Geometry,
precision, resource, field and protected-edge restrictions remain operation-specific;
schema-valid input can still reject atomically. Surface-distance certificates
refer to complete represented triangle surfaces, while fairing's objective refers
to its documented finite subdivision samples. Neither certifies a smooth limit
surface or animation quality.

Direct Rust, named selection, scalar program and JSONL interfaces are available.
Native capability order appends `quad_pole_route_v1`, `quad_support_rows_v1`, then
`subdivision_patch_fair_v1`; recovery guards include current state, history and
retained receipts. Read each feature guide's runnable example and discover the
current contract with `describe_operation` before composing requests.

## Connected acceptance

The [combined workflow driver](../scripts/verify_quad_shape_control.py) composes
pole routing, longer generated support insertion, nonuniform pinned spacing and
finite fairing on one connected 980-quad face cage, followed by neutral, partial
blink and smile poses with 3,920-quad subdivision, exports and native continuation.
Independent checks cover outside fields, oriented faces, profile/harmonic targets,
finite bending, topology and actual retained subdivision stencils.

Recorded verification (`artifacts/quad-shape-control/verification.md`, archived) reports
30 exact CPU/Metal mesh pairs, 12 byte-identical GLB pairs and all 24 exports valid
without errors/warnings. The finite cheek bending metric falls about 30% with the
same pose controls. The full workspace passes 1,370 Rust tests, with no failures
and one existing ignored diagnostic. Fairing remains bounded and the coarse
fixture retains visible pinching; this is no general animation-quality guarantee.
