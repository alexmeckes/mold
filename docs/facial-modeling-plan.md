# Facial modeling tools

Optimization remains paused. This milestone adds four bounded modeling operations
through direct Rust, named selections, scalar construction programs, JSONL discovery,
preview/commit, replay and native persistence:

| Operation | Modeling purpose | Explicit boundary |
| --- | --- | --- |
| [Surface-offset bands](surface-offset-band.md) | Physical-width eyelid, lip and seam loops | Closed authored curves on a consistently developable triangle patch; mitered parallels, not general geodesics |
| [Irregular quad fills](irregular-quad-fill.md) | Close uneven cheek, brow and mouth-corner boundaries | Explicit quad connectivity and interior guides, with validated disk topology and bounded poles |
| [Variable-density remeshing](variable-density-remesh.md) | Fine triangle spacing near features, coarse spacing elsewhere | Authored vertex target field, protected boundaries and inspectable remaining violations |
| [Volume ARAP](volume-arap.md) | Move jaw and cheek handles while retaining enclosed volume | Explicit complete closed components, hard handles, bounded constrained solve |

The native capability is `facial_modeling_tools_v1`. Geometry planning and
validation remain CPU work; publication uses the configured recipe executor.
`inspect_density_remesh` and `inspect_volume_arap` are explicitly CPU-derived,
revision-guarded reports. No optimization or performance claim is part of this work.

The [runnable scalar example](examples/facial-modeling.jsonl) creates a triangle
patch, resolves its field through a count-checked vertex target and regenerates its
target length. Surface routes resolve each authored face independently. Volume
components and handle groups resolve separately on every regeneration. Use generated
schemas rather than predicting mesh IDs.

Acceptance uses independent physical-width/area checks, irregular-boundary disk
checks, target-field interpolation, analytical signed volume and constrained
stationarity cases. The combined workflow builds a connected stylized head with
eyelid/lip loops and a mouth cavity, then exercises cheek/jaw deformation, localized
density and sampled subdivision inspection on CPU reference and actual GPU recipes.
Retained drivers and results live in the milestone directory (`artifacts/facial-modeling-tools`, archived).

These operations do not provide automatic facial anatomy, general quadrangulation,
surface-wide shortest-distance fields, continuous subdivision limit surfaces,
collision-certified tissue deformation or rigging. Their supported inputs and
failure cases are documented in the four feature guides.

## Observed workflow boundary

The connected head's cut topology is valid, but direct smooth Catmull–Clark
inspection rejects its valence-two interior support vertices. Triangulation and
several explicit local crease policies still produce invalid folded/crossing quads.
The acceptance therefore distinguishes two results: smooth sampled subdivision of
the rounded deformation fixture, and explicitly all-sharp, faceted refinement of
the detailed head. The latter preserves the represented shape and does not certify
smooth character subdivision. Supporting smooth evaluation of these cut cages is a
concrete remaining modeling task.

The detailed head also pins its thin feature supports during volume deformation;
coarser jaw/cheek controls and free vertices remain active. Density targets retain
protected-edge and edit-budget violations rather than reporting false convergence.
See the recorded verification (`artifacts/facial-modeling-tools/verification.md`, archived)
for source, controls, actual backend and evidence.

The later [subdivision-ready topology milestone](subdivision-topology-plan.md)
passes two smooth levels on a newly authored all-quad facial cage. It preserves
this historical cut-head rejection and does not relax its validation guards.
