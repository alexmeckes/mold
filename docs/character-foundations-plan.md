# Character modeling foundations

Optimization remains paused. This milestone covers the character tools discussed
after the wrist workflow, with bounded algorithms and API contracts rather than
an unrestricted sculpting or automatic character-authoring claim.

## Implementation and acceptance

| Area | Implementation | Acceptance |
| --- | --- | --- |
| Organic shaping | Connected edge-distance falloff, explicit masks and pins, transforms and volume-constrained relaxation | Disconnected surfaces stay fixed; pinned landmarks stay fixed; enclosed volume checked independently |
| Symmetry | Geometric correspondence reconstructed on replay; explicit symmetry constraints and symmetrize | Paired edits and fixed centerline, ambiguous/missing matches reject |
| Sculpting | Deterministic grab, inflate, crease and smooth strokes | Repeatable strokes, masks, pins, topology and fields retained |
| Quad flow | Local two-quad edge rotation and existing conforming local subdivision | Genuine quad corners, boundary preservation, pole/valence change, field policy |
| Retopology | Surface-constrained quad drawing, boundary extrusion and relaxation | Explicit reference faces, distance bounds and source-surface membership |
| Subdivision and detail | Read-only subdivision evaluation and serializable multiresolution detail | Coarse cage unchanged, detail evaluated/rebuilt with explicit correspondence guards |
| Deforming characters | Skeletons, editable normalized weights, barycentric transfer, morph targets and posed inspection | Analytic one/two-bone cases, morph deltas, stale binding rejection and deformation diagnostics |
| Character export | Skinned and morph-target GLB | Actual glTF skin/weight/target data and independent validator |

Model mutations use ordinary operation plans and configured recipe execution.
Derived evaluation and character export are explicitly CPU utilities. Typed inputs,
JSONL discovery and serialized state make all delivered functionality inspectable.
Programs retain semantic, count-checked targets for mutable mesh operations; derived
character definitions are explicit data with source correspondence guards.

Sol 6.1 agents implement the geometry, topology and character deformation modules.
The orchestrator integrates document/program/API contracts, reviews the implementations
and runs the combined head/shoulder workflow. Focused tests precede full workspace
and actual-Metal checks. Current acceptance results are recorded only after execution.
