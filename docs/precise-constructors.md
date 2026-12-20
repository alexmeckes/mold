# Precise revolutions, sweeps and matched lofts

Optimization is paused. These constructors append authored f64 geometry to an
explicit precise document. They use the configured compensated position recipes
and publication guards, including contact checks. They are separate from ordinary
Scalar programs. Begin with `precise_begin`; discover `precise_revolve`,
`precise_profile_sweep`, `precise_loft` and `precise_open_sweep` with
`describe_operation`, and discover the `precise_apply`/`precise_prepare` envelopes
with `describe_command` or `schema`.

The [small editable example](examples/precise-constructors.jsonl) creates a hollow
sampled revolution, changes its angular sample count, and returns to baseline:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-constructors.jsonl
```

Each direct command contains `source`, `params` and optional `output_prefix`. The same
constructor can be a feature with `operation` equal to `revolve`, `profile_sweep`,
`loft` or `open_sweep`, and complete `source`/`params`. It has no face target.
The immutable source retains authored corner coordinates, material, shading,
optional per-corner colors and the `uv1` flag. Precise feature-stack parameter
edits use `edit_revolve`, `edit_profile_sweep`, `edit_loft` or `edit_open_sweep`,
the feature `name` and complete `params`. Use `edit_batch` for coupled controls.
A live stack accepts only its parameter edits as modeling commands.

| Constructor | Source | Parameters and supported geometry |
| --- | --- | --- |
| `precise_revolve` | `points` is an implicitly closed simple boundary of `[radius,height]` pairs about local Z. Radius is nonnegative. | `angle_degrees` is greater than zero and at most 360; `segments` is 3–64 and each angular step is less than 180 degrees. Full turns share their seam. An axis-touching profile needs exactly two adjacent exact zero-radius points; poles are shared. Partial turns are capped. |
| `precise_profile_sweep` | A precise profile with `outer` and ordered named `holes`; outer winding normalizes to CCW and holes to CW. | `path` has 2–64 distinct finite 3D stations, `up` establishes the first local Y, and `cap_ends` defaults to true. Station tangents average neighboring unit chords; a minimal rotation transports the frame. Local X is Y cross tangent. Duplicate stations, ambiguous up and path reversals reject. |
| `precise_loft` | `sections` contains 2–32 precise profiles with matching ordered hole names and corresponding corner counts. | `heights` contains one strictly increasing finite Z value per section; `cap_ends` defaults to true. Sections are authored XY coordinates, with matching material, shading and attribute channels. Corresponding corners form represented triangle/quad strips. |
| `precise_open_sweep` | `points` is a physical XY open polyline with 2–64 distinct corners, without an implicit closing segment. | `path` and `up` follow the sweep frame contract. The result is an open quad sheet suitable for `precise_quad_shell`. It has no end caps or solid-volume claim. |

Closed profiles have at most 64 total corners and 16 uniquely named holes.
`detail_roles:true` is unsupported for sweep and loft sources: these constructors
publish their own correspondence roles, rather than profile-solid cap-triangle
detail domains. Colors follow the authored corners through winding normalization.
Loft correspondence uses corner indices after winding normalization; it does not
infer cyclic ring alignment. Supply corresponding normalized ring starts.
Each constructor has an 8192 generated vertex/face budget, plus existing global
entity and represented-triangle bounds. Its numerical scale is the minimum of
the generated whole-mesh feature scale and an independent authored-section
edge/clearance bound, taken across every source section. Exact dyadic distances
produce a conservative power-of-two lower bound for section edge lengths and
boundary clearances, including near-adjacent hairpins and nonadjacent open-section
edges. This applies with or without caps; a narrow hole gap cannot disappear from
the audit merely because no cap triangles were generated. Every authored anchor
and generated target coordinate must remain finite and have absolute magnitude
at most `1e8` times that minimum scale. Compensated recipes retain a maximum
position error of `2e-6` times the same scale. Unrepresentable or unauditable tiny
clearances reject; authored coordinates and tolerances are not rounded or relaxed.
Zero-area, self-contacting, intersecting, folded, or poorly conditioned output
rejects atomically. These are sampled meshes; no smooth analytic revolution,
pipe or loft surface is retained.

New faces use per-face unit UV0 charts: triangles have `[[0,0],[1,0],[0,1]]`
and quads have `[[0,0],[1,0],[1,1],[0,1]]`. Enabling `uv1` copies that chart to
UV1. New edges have `seam:true` and `crease:0`; these charts are not a continuous
surface parameterization. Source material, shading and per-corner colors follow
the constructor correspondence rules; unrelated existing geometry and attributes
remain unchanged.

Face outputs include `faces`, `sides`, `start_cap` and `end_cap`. Sweep and loft
add `outer_walls`, `hole_walls.NAME` and `ring_K.segment_I` for normalized corner
correspondence across interval K. Sweep, loft and open-sweep face rows use `row_K`.
Revolution publishes `surfaces.edge_I`. Vertex rows use `vertices.row_K`;
sweep and loft also publish `vertices.start`/`vertices.end` and matching
`edges.start`/`edges.end` boundary families. Open sweeps add left/right vertex and
edge boundaries. Inspect actual outputs and count-check every dependency. A
partial revolution's cap roles and a full revolution's empty cap roles differ.
For a full revolution, `vertices.end` and `edges.end` alias the start roles.
An on-axis profile edge has no generated surface edge and is omitted from those
edge roles; inspect their cardinality before treating them as a loop.
References remain revision-scoped; clients must handle u64 identifiers losslessly.

Parameter edits retain the source, constructor kind, path station count and loft
section/height count. Path coordinates, frame up, angular extent, segment count, heights and cap
parameters can change within the geometry contract. Authored source corner
coordinates remain immutable. Local-Z revolutions and parallel-XY lofts can be
oriented through existing precise rigid placement; each append still validates
contacts before the dependent placement runs. Any
failed downstream selection or geometry check rejects the entire regeneration.
Native recovery requires `precise_constructors_v1`, including retained history,
request replay and undo branches. The existing 64 MiB checkpoint bound remains.

The [workflow verifier](../scripts/verify_precise_constructors.py) freezes four
constructor controls and a bent intake assembly before issuing requests:

```sh
python3 scripts/verify_precise_constructors.py --mode both --out artifacts/local/my-precise-constructors
PYTHONPATH=scripts python3 -m unittest scripts/test_precise_constructors.py
```

The assembly contains a hollow elbow, a three-section sampled round-to-rectangular
transition, a revolved collar, a plate with two mounting holes, and an open
U-section rail continued through precise shelling. Its five parts remain separate
components. Collar/elbow and elbow/transition interfaces have fixed 0.125 axial
gaps; the elbow/transition outer and bore rings match after that translation.
The collar shares the inlet bore radius and has a larger outer radius. This
establishes aligned assembly interfaces, without a welded or Boolean-joined duct.
The eight-corner outlet has four flats and four short corner chamfers.
The transition is authored at a separated staging position before rigid placement,
so each constructor append satisfies the same contact guards.

The oracle uses independently authored coordinates and frame expectations for the
frozen planar bend. It checks each final named component independently and the
complete assembly, including bounds, position correspondence, oriented incidence,
closed vertex fans, Euler characteristic, fields and output membership. Component
volume errors cannot cancel in the whole-assembly sum. Revolution
volume uses the sampled polygon factor, rather than ideal pi. A divergence
integral over independently authored ring strips checks sweep and loft represented
volume. Warped loft quads follow their declared triangle diagonal; a smooth
cross-section Simpson integral is a separate diagnostic and is not substituted
for that volume. Open-sheet volume stays unclaimed. Rail shell positions use
independent represented-triangle area normals, with the authored centered
thickness. Export checks decode actual GLB triangles and their winding; exported
volume is diagnostic under the separate unchanged f32 position gate.

The driver exercises direct-command previews, private stack previews/discard,
successful prepare/commit, idempotent replay, atomic invalid controls and a coupled
invalid batch, changed-state native continuation, undo/redo, and a return to
baseline. Immediate unchanged checks use read-only mesh, revision, output/selection, feature
control/source-summary and undo/redo-availability snapshots. Those checks do not
compare the native history or request ledger. Baseline/changed/returned native
roundtrips compare the immutable source and retained state; one coupled invalid
batch also compares full native state before/after rejection, allowing allocator
reservations. Checkpoints are retained as gzip, with temporary recovery saves
removed. Protocols retain full requests and response hashes.
Source/executable hashes and a source overlay bind a run without copying binaries.
The client allows 600 seconds for each JSONL response, including full retained-
history native validation; the effective allowance is recorded in metadata. A
response timeout is a transport/wait outcome, rather than a geometry rejection.
This client allowance does not change engine geometry/work bounds, tolerances,
retained history, or the 64 MiB checkpoint limit.
Actual GPU/reference equality is a separate gate from the geometry oracle. An
unexecuted driver establishes no acceptance, performance or portability claim;
recorded results belong in [verification history](verification-history.md).

The retained paired intake acceptance (`artifacts/precise-constructors/README.md`, archived)
passes baseline, changed and returned states on CPU reference and Apple M5 Pro /
Metal, with exact meshes, fields, roles, sources, GLBs and normalized requests.
The five parts remain separate. Canonical baseline geometry, attributes and named
memberships restore exactly; generated IDs, revisions and history advance.
See the metrics (`artifacts/precise-constructors/acceptance-metrics.json`, archived) and
check scope (`artifacts/precise-constructors/coverage-summary.json`, archived) for precise
gates and verification boundaries. Optimization remains paused.
