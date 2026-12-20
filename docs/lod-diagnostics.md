# LOD feasibility, rejection diagnostics and sampled assessment

Use these ordinary-session CPU diagnostics to distinguish a triangle target,
valid construction and sampled fidelity. All commands are read-only: the source
mesh, document revision, history and native capabilities remain unchanged.
Precise sessions require their separate APIs and reject these commands.

Discover the request and report types before constructing a client:

```jsonl
{"command":"describe_command","command_name":"inspect_lod_feasibility"}
{"command":"describe_command","command_name":"generate_lods"}
{"command":"schema"}
```

The bundle includes `lod_options`, `quality_lod`, `lod_diagnostics`,
`lod_feasibility`, `lod_assessment_options` and `lod_assessment`. The generation
description retains its `lods` payload schema and also publishes
`result_schema_with_assessment` for the complete assessed result.

## Inspect protected features first

For an existing ordinary mesh, request a preflight without reducing it:

```jsonl
{"command":"inspect_lod_feasibility","targets":[60,40],"method":"qem"}
```

The result contains `report`, `document_id`, `revision` and the explicit CPU
derivation backend. Omitting `method` selects `midpoint`. Targets follow the same
1–8 positive, strictly decreasing sequence contract as generation. Source limits
remain 2,048 vertices and 4,096 polygons.

Optionally pass `"max_error": 0.01` to include a displacement-packing lower
bound for that original-cluster vertex displacement budget. The value must be
finite and nonnegative in source coordinate units; zero is valid. This is separate
from sampled surface-distance thresholds and QEM ranking cost. Omit it to preserve
the existing report exactly. The optional `displacement_packing` evidence is
applicable only to the verified closed sphere-topology QEM/quad-aware domain;
other methods/topologies report why it is unavailable. Its bounded witness proves
a necessary vertex/triangle floor, not that any target above it is achievable.
Read `displacement_packing.witness_vertices` as lossless vertex IDs at the
reported document revision. Each pair has an axis gap greater than twice
`effective_radius`, an outward-rounded enclosure of the reducer's displacement
limit. Two such source vertices need distinct surviving representatives.
For a verified closed genus-zero triangulation, `k` representatives require at
least `2k - 4` triangles. The combined floor is the larger of this bound and
the persistent-pin bound. When `work_limited` is true, the completed witness
still supplies a valid lower bound. The inspector only reads the current mesh.

```jsonl
{"command":"inspect_lod_feasibility","targets":[60,40],"method":"qem","max_error":0.01}
```

Feasibility reports `source_triangles`, exact initial `protected_vertices`,
`persistent_protected_vertices`, `excluded_uncertain_protected_vertices`,
`necessary_triangle_floor`, `no_initially_eligible_edges`, topology checks and
per-target `status`/`proof`. Boundary, seam, crease, material/shading and UV/color
discontinuities can constrain reduction. Initial attribute-only pins can disappear
after neighboring faces are removed; counting every initial pin as permanently
protected would give an unsound lower bound.

For QEM/quad-aware only, the necessary bound `F >= 2P - 4` uses persistent seam/
crease endpoints as `P`. It is available only after verifying a nonempty connected
closed oriented represented triangulation with one-cycle vertex links, no
isolated vertices, distinct triangles and Euler characteristic two. The reducer's
topology preservation is also required. A target below this bound is `impossible`
with proof `below_persistent_protected_vertex_floor`. When no initial edge is
eligible, an unmet target is `impossible` with proof
`no_initially_eligible_edges`, independently of that floor. An unavailable floor
is `null`, with explanations in `floor_unavailable_reasons`.

Every other target is `not_proven_impossible`, which is not a reachability claim:
displacement bounds, topology, orientation, contact checks, candidate availability
and the attempt budget can still stop reduction. Preflight does not simulate all
collapses or certify surface fidelity. Midpoint never receives the protected-vertex
floor because its preservation contract differs; the no-eligible-edge proof still
applies.

## Generate and assess together

```jsonl
{"command":"generate_lods","targets":[60,40],"max_error":0.5,"options":{"method":"qem","attribute_weight":1},"assessment":{"quality":{"max_samples_per_direction":128},"maximum_sampled_distance":0.1,"maximum_sampled_normal_deviation_degrees":15}}
```

With `assessment` present, generation first inspects feasibility against the
unchanged source, then derives each LOD, then measures each LOD against that same
source. An unfavorable feasibility report does not skip generation. The result
contains `lods`, `feasibility`, `assessments`, `document_id` and `revision`.
Omitting `options` in this branch selects default midpoint reduction with the
extended `QualityLod` report. Each level still derives independently from the
original source; assessment does not modify meshes, relax guards or retry with a
different target.

With `assessment` omitted, the existing response envelopes remain: omitted
`options` returns legacy midpoint reports, and explicit `options` returns extended
reports. Rust callers use `game::derived::inspect_lod_feasibility`,
`lod_chain_with_options` and `assess_lods` directly.

Each assessment separates these outcomes:

| Field | Meaning |
| --- | --- |
| `target_reached` | Actual represented triangle count meets the requested target. |
| `geometry_valid` | Returned mesh passed the assessment's geometry validation; failure returns an error. |
| `distance_status` | Combined sampled distance meets the supplied distance threshold, or `not_evaluated` when absent. |
| `normal_deviation_status` | Combined sampled geometric-normal deviation meets the supplied angular threshold, or `not_evaluated` when absent. |
| `sampled_quality` | `fail` if any supplied threshold fails, `pass` if supplied thresholds pass, `not_evaluated` if none were supplied. |
| `quality` | Full quality report, including both comparison directions, sampling options and hotspots. |

Thresholds are explicit optional finite nonnegative maxima in source coordinate
units and degrees; the angular maximum must be at most 180 degrees.
`assessment: {}` still measures quality but produces `not_evaluated` quality
states. It does not establish an acceptance policy. A valid mesh can miss its
triangle target; a reached target can fail sampled quality.

The comparison uses bounded deterministic represented-surface samples in both
directions. Its scope is `sampled_not_certified`; even a `pass` is not a continuous
Hausdorff bound, silhouette guarantee, analytic-surface guarantee or production
asset acceptance. Normal deviations use oriented geometric triangle normals,
not shading normals. Keep both direction reports and their sampling settings.
See [mesh quality inspection](mesh-quality.md) for sampling and work limits.
`max_error` remains the original-cluster vertex displacement bound and is separate
from either sampled threshold or the QEM ranking cost.

## Read why a level stopped

QEM and quad-aware `QualityLod` reports include optional `diagnostics`.
`rejections` counts the first rejecting guard for each attempted finite-cost placement;
`last_pass_rejections` restricts those counts to the last generation pass.
Categories distinguish displacement, topology/link, orientation, represented
contact/intersection, other validation, target undershoot and no progress.
The contact/intersection category requires a typed intersection failure; other
validation includes structural, precision and resource errors. Cumulative
`candidate_attempts` equals `collapsed_edges` plus the sum of `rejections`.
A candidate that would fail multiple guards contributes only its first observed
failure. Counts are observations of the current guard order, not independent
tests of every hypothetical failure.

`protected_edge_skips` and `last_pass_protected_edge_skips` are generation-stage
prefilter counts, separate from attempted-placement rejection counts. They count
repeated edge visits across passes, including protected endpoints and incompatible
optional attribute channels; they are not unique edges. A pass ends after one
accepted collapse or exhaustion of its available work. `passes`,
`last_pass_attempts`, `last_pass_collapsed_edges` and `budget_exhausted` help
separate progress, exhausted candidates and an unmet target stopped at the existing
4,096-placement budget per level.

Legacy midpoint has no per-placement rejection diagnostics; its extended report
omits `diagnostics`. Older serialized extended reports also deserialize without
that field. Do not treat its absence as zero rejected placements. Existing
midpoint construction/validation behavior remains distinct from the QEM and
quad-aware guards; these diagnostics do not strengthen it or make all reducers
equivalent. Read [LOD method contracts](game-assets.md#export-and-derived-meshes)
for method-specific topology and attribute behavior. No performance or automatic
quality advantage is implied.

## Frozen game-asset verification

The retained report (`benchmarks/mesh-lod-diagnostics-2026-10-31.json`, archived) records
27 passing focused CPU tests and one rerun of the two
[frozen game assets](deep-lod-assets.md). All six complete LOD outputs match the
prior retained outputs exactly after removing the new diagnostics field, including
mesh data, attributes, counts, costs, displacement and attempt counts. Full
validation and protected-feature audits pass; sampled quality reports also match.

With explicit example limits of 0.05 m sampled distance and 45° normal deviation:

| Asset | Requested → actual triangles | Sampled quality | Final-pass stopping evidence |
| --- | --- | --- | --- |
| Pod | 180 → 180 | Pass | Target reached. |
| Pod | 120 → 120 | Fail | Target reached; sampled distance exceeds the supplied limit. |
| Pod | 60 → 66 | Fail | 273 displacement and 2 topology/link rejections. |
| Housing | 324 → 324 | Pass | Target reached. |
| Housing | 216 → 296 | Pass | All 94 attempted placements reject on displacement. |
| Housing | 108 → 296 | Pass | All 94 attempted placements reject on displacement. |

Both stalled housing targets are also below its proven persistent-pin floor of
236 triangles. That necessary bound and the observed displacement rejections are
different facts: neither proves what the result would be under another policy.
The example quality limits are not defaults or production acceptance gates.

Verification used the pinned release CPU build and explicit-reference CLI. One
test initially assumed isolated vertices were valid; the existing validator
correctly rejects them. The test expectation was corrected and the assessment
tests rerun; no geometry guard changed. Logs and complete fixture data are retained
in the compressed evidence (`benchmarks/mesh-lod-diagnostics-2026-10-31-evidence.tar.gz`, archived).
Full workspace/GPU tests, native replay and rendered appearance acceptance were
not run for these read-only diagnostic additions. No speedup is claimed.
