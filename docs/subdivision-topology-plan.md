# Subdivision-ready character topology

Optimization remains paused. This milestone adds authored topology operations for
building facial cages that can undergo smooth sampled subdivision:

| Operation | Purpose | Boundary |
| --- | --- | --- |
| [Mixed-face patch replacement](quad-patch-replace.md) | Replace a triangle/quad/polygon disk with authored quads | Fixed boundary, explicit guides/connectivity, bounded bidirectional surface deviation |
| [Curved quad inset bands](quad-inset-band.md) | Build nested eyelid, lip and socket rings with an inner cap | One quad chart, dimensionless inset fractions, signed chart-normal offsets |
| [Curved quad-strip removal](quad-strip-remove.md) | Remove a redundant interior support row | Two regular quad rows around one closed loop, fixed outer boundaries and explicit surface-error bound |

All three expose direct Rust operations, named document selections, scalar programs,
JSONL discovery, previews, replay and native persistence. The capability guard is
`subdivision_topology_tools_v1`. Geometry planning and audits remain CPU work;
publication uses the configured recipe executor with no implicit CPU fallback.

The [runnable example](examples/subdivision-topology.jsonl) triangulates a plane,
replaces it with an authored quad, builds three nested rings, removes the first
interior row and regenerates an authored fraction. Targets use named outputs with
explicit entity kinds and counts. Direct strip parameters use `params.max_surface_error`;
the scalar program edit exposes `max_surface_error` directly and preserves its
f64 scalar precision, so rounding cannot enlarge the authored error threshold.

The recorded acceptance (`artifacts/subdivision-topology-tools/verification.md`, archived)
passes from one eye patch to a connected head with eye and mouth cavities,
redundant-row removal, jaw/cheek deformation and two smooth subdivision levels.
The 86-quad cage reaches 344 then 1,376 quads with zero creases, independently
checked Catmull–Clark stencils, native continuation and exact CPU/Metal agreement.
The previous [cut-head limitation](facial-modeling-plan.md#observed-workflow-boundary)
remains recorded; this work authors replacement topology rather than relaxing the
existing numerical or intersection guards.

These operations do not infer facial anatomy, automatically quadrangulate arbitrary
meshes, provide continuous limit surfaces or establish GPU scaling benefits.
