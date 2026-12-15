# Authored variable-density triangle remeshing

`remesh_density` extends [triangle patch remeshing](character-remesh.md) with an
explicit positive target edge length at every selected patch vertex. Author small
values around eyelids and lips and larger values across cheeks. The field is a
material scalar carried by vertices: an inserted or collapsed midpoint receives
the arithmetic mean of its two parent values. Tangential relaxation carries its
vertex's existing value. Projection onto the sampled reference can move a midpoint;
field interpolation follows its parent edge, rather than resampling a world-space
texture or inferring anatomy.

The target of an edge is the arithmetic mean of its endpoint values. Edges longer
than `4/3` of that target are split; edges shorter than `0.8` are candidates for
link-condition collapse. The optional [quality policy](character-remesh.md) adds
guarded angle-improving flips and sampled-reference curvature sizing. There is no
automatic quad retopology, density painting, or guarantee that every density
transition is achievable.

Direct `Operation::RemeshDensity` takes `faces`, `pins`, a `reference`, and
`DensityRemeshParams`. Its `target_lengths` contains exactly one
`{vertex, target_length}` entry for every patch vertex. Missing, duplicate, unrelated,
nonfinite and nonpositive samples reject. Lengths are at most `1e6`. Selection edits
use disjoint named vertex groups with a target length for each group; program edits
use count-checked vertex targets and scalar lengths. Those targets resolve again on
regeneration. Obtain the authoritative wrapper shapes with
`describe_operation` for `remesh_density` and inspect
[the facial modeling example](examples/facial-modeling.jsonl).

The bounds and protections from uniform remeshing apply: an edge-connected patch
of 1..512 ordinary triangle faces, at most 1536 authored field samples, 1024 distinct
patch pins, 1..16 passes, 1..256 total accepted splits/collapses/optional flips, relaxation in
`[0,1]`, explicit sampled reference and full mesh validation. Fixed patch boundaries,
seams, crease edges, shading/material transitions and UV0/UV1/color discontinuities
retain their endpoints and edges. User pins retain their positions and identities.
Source vertices must already lie on the selected reference within
`min(vertex target length, local edge/altitude scale) * 2e-6`. The implementation
transfers continuous corner fields through midpoint interpolation, retains material
and shading, audits projection and represented f32 geometry, and rejects an invalid
candidate before publication.

The output roles are `faces`, `vertices.inserted`, `vertices.moved`,
`vertices.pinned`, `edges.patch`, and `edges.protected`. References are revision-scoped;
consume named outputs or count-checked targets for continuation.

`character_surface` inspection `inspect_density_remesh` returns a CPU-derived
`DensityRemeshReport` without publication. It includes the ordinary `remesh` report,
the candidate’s final `target_lengths`, and every remaining violating edge with its
endpoints, measured length, local target, and whether its edge is protected. A
nonprotected violation can still be blocked by pins, local validity checks, reference
projection, neighboring long-edge checks, or an iteration/edit budget. `converged`
is true only when **all** patch edges, including protected boundaries, satisfy both
length bounds. `budget_exhausted` reports reaching the accepted edit limit; it does
not establish why every remaining edge failed. A valid constrained result may have
`converged:false`. Final scalar values are returned as f32; interpolation and length
classification use f64 internally.

New vertex IDs in this read-only report belong to the private candidate, not the
live document. They are not revision references or a promise of IDs in a later
commit: discarded previews and failed composites may advance the document allocator.
Resolve named outputs from the actual publication before continuing an edit.

This is the CPU topology planner followed by the configured recipe executor and
publication validation. An inspection report does not certify GPU execution. The
existing uniform `remesh_triangles` serialization and algorithm remain available.

`DensityRemeshParams.quality` uses the same optional `RemeshQuality` object as
uniform remeshing. Omission preserves the existing density algorithm and wire
shape. Curvature settings are fixed numerical controls in program edits; authored
group lengths retain their Scalar controls. The effective target is always the
minimum of the carried authored field and the sampled curvature suggestion. The
curvature minimum does not raise an authored value below it. Split/collapse values
start with endpoint means and may refine at their projected positions; relaxation
can refine the carried value without coarsening it. Curvature uses only the frozen
explicitly selected reference domain. The report's `target_lengths` and violating
edge thresholds use these effective values, and `remesh.quality` separately records
flips and minimum-angle measurements. Accepted flips share the 256-edit cap with
splits/collapses; `converged` continues to describe edge lengths alone. See the
[uniform guide](character-remesh.md) for exact bounds and limitations.
