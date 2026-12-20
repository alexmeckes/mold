# Primitive constructors and profile sweep

Closed-path sweeps now have a separate [documented contract](modeling-primitives.md#closed-sweeps);
this guide retains the open-sweep contract and original workflow evidence.

This milestone adds sphere, cone, frustum, torus and capsule constructors, plus a
bounded open-path sweep of a planar profile with named holes. The bent hollow tube
demonstrates parameter edits, material preservation, failure recovery, native
persistence and OBJ export. Optimization remains paused.

## Primitive constructors

Constructors produce centered, Z-axis polygonal meshes. They reuse the owned
profile/revolve implementation and its validation; no external geometry library
is involved. They follow the existing primitive rule: the source mesh must be empty.

| Kind | Dimensions | Sampling |
| --- | --- | --- |
| `sphere` | `radius > 0` | `segments`: 3–64; `rings`: 2–63 latitude intervals |
| `cone` | `radius > 0`, `height > 0` | `segments`: 3–64 |
| `frustum` | `bottom_radius > 0`, `top_radius > 0`, `height > 0` | `segments`: 3–64 |
| `torus` | `major_radius > minor_radius > 0` | `segments`: 3–64; `minor_segments`: 3–64 |
| `capsule` | `radius > 0`, `cylinder_height >= 0` | `segments`: 3–64; `hemisphere_rings`: 1–31 per hemisphere |

Dimensions must be finite. Capsule total height is `cylinder_height + 2*radius`;
zero cylinder height produces the sampled sphere limit. Cone radius refers to the
bottom at `z=-height/2`, with its tip at `z=height/2`. Frustum bottom/top use the same
axis convention. Coarse counts describe faceted approximations, not smooth analytic
surfaces. Unsupported or unrepresentable outputs reject rather than clamp dimensions.

The model exposes `Primitive::{Sphere,Cone,Frustum,Torus,Capsule}` and matching
program actions with scalar dimension expressions and literal sample counts. All
generated faces use the standard `faces` output. Profile/revolve scratch IDs remain
reserved; public IDs are never renumbered to hide intermediate allocation.

Example low-level JSONL command:

```json
{"command":"apply","request_id":"sphere","expected_revision":0,"commands":[{"command":"operation","output_prefix":"ball","operation":{"kind":"primitive","parameters":{"kind":"sphere","radius":1,"segments":16,"rings":8}}}]}
```

Constructor trigonometry and shared revolve evaluation generate host-side primitive
constants. Existing GPU literal recipes construct the returned mesh from those
constants, as for the existing cylinder. This does not claim GPU trigonometry.
See the constructor report (`artifacts/primitive-constructors/report.json`, archived) and
individual viewers for sphere (`artifacts/primitive-constructors/sphere.html`, archived),
cone (`artifacts/primitive-constructors/cone.html`, archived),
frustum (`artifacts/primitive-constructors/frustum.html`, archived),
torus (`artifacts/primitive-constructors/torus.html`, archived) and
capsule (`artifacts/primitive-constructors/capsule.html`, archived).

## Sweep geometry contract

`Operation::Sweep { face, path, initial_up, twist_degrees }` consumes one isolated
profile in XY at exactly z=0. Outer and named inner boundaries are supported. Other
mesh components may exist but cannot share vertices with the profile. Profile
coordinates are interpreted relative to local XY origin, without automatic centering.

`path` contains 2–64 explicit finite 3D sample points. The path is open, has no
zero-length segments, and rejects sharp reversals where adjacent unit directions
have dot product <= -0.999. Direction magnitudes <= 1e-20 are numerically unsupported.
There is no automatic path resampling, spline fitting or corner miter construction.

Frames are defined as follows:

1. Endpoint tangents follow their adjacent segment. An interior tangent is the
   normalized sum of its two adjacent unit segment directions.
2. `initial_up` projected perpendicular to the first tangent defines local Y;
   local X is `cross(Y, tangent)`. Parallel, near-parallel or zero up vectors reject.
3. Minimal-rotation parallel transport carries the frame between sampled tangents.
4. Total `twist_degrees` is applied about each tangent in proportion to cumulative
   polyline arc length. Total magnitude is at most 3600 degrees, and each interval
   must receive at most 90 degrees of twist. Sparse requests that would hide a full
   twist reject with a request for more path samples.

The engine generates one cross-section at each path point. It triangulates every
side panel, since bent or twisted panels need not be planar. The diagonal is chosen
in canonical +Z profile orientation so reversing source winding does not change
the side surface. The two end caps preserve logical holes, names, materials and UVs.
This produces a closed material boundary around an open bore.

The profile's original vertex IDs are reused at the first mapped section; all other
section vertices and output faces receive fresh IDs. The source face is consumed.
Each generated face records source-face provenance, and unrelated components retain
their IDs and attributes.

| Face output | Meaning |
| --- | --- |
| `faces` | All generated faces |
| `start_cap`, `end_cap` | Logical end faces with original holes |
| `outer_walls` | Triangulated exterior panels |
| `hole_walls` | All inner panels |
| `hole_walls.<name>` | Panels for one named hole |
| `surfaces.edge_i` | Panels for one flattened source boundary edge |

Edge indices follow the source face corner order. They do not promise semantic
identity through arbitrary profile reordering. Each source boundary edge receives
a separate side UV chart: U spans that edge, V follows normalized polyline distance.
All actual chart discontinuities are marked as seams. Source seam/crease flags
transfer to corresponding edges at each sampled section.

## Numerical and modeling limits

CPU code computes frames and logical topology. GPU affine recipes map profile
coordinates into the sampled sections. Before allocation, ordered f32 recipe
results are checked against f64 frame mapping, bounded by `2e-6 * section_extent`.
The section extent is based on distances from a source vertex; path length and
absolute placement cannot enlarge the permitted cross-section error. A separate
coordinate-range guard protects this approximate audit from extreme ratios.

This is an eligibility check, not an exact numerical certificate. GPU output still
receives full readback validation, including exact represented-coordinate surface
contact checks. Invalid path/section geometry, self-contact, insufficient precision,
entity/triangle budgets and ID overflow reject before publication. No CPU execution
fallback silently substitutes for the requested GPU backend.

Circular sections are inscribed polygons. The difference between outer and bore
radii defines radial wall thickness at sampled sections. **Thickness between bent
or twisted sections is not guaranteed constant.** This is a triangulated sweep
through explicit sections, not an analytic constant-thickness pipe or CAD elbow.
The initial workflow therefore uses an independent analytic volume for the straight
zero-twist baseline, and structural/spatial checks for the bent result.

## Programs and persistence

`SelectionOperation::Sweep` requires exactly one face. Program `Edit::Sweep` accepts
scalar expressions in path coordinates, initial-up components and twist. The
[tube program](../artifacts/bent-hollow-tube/tube-program.json) uses independent
outer/bore radii, bend, first-segment length, endpoint Z and twist parameters. The
existing scalar language is affine in one parameter; it does not automatically
solve radius/thickness constraints or derive endpoint Z from two parameters.

Construction programs regenerate atomically from their saved base. Rejected edits
leave published mesh, parameters, history and revision unchanged. Successful edits
require resolving fresh generated references. Save/reopen, replay and undo/redo
retain their existing contracts.

Native capabilities now include `rotational_primitives_v1` and `sweep_v1`. Genuine
older checkpoints migrate on load. Required capabilities cannot be removed from
feature commands/programs retained in current content, history or the request
ledger, including abandoned edit branches. Geometry alone is not used to infer its
construction history. OBJ export triangulates holed caps and preserves material and
corner-UV data; the native checkpoint retains logical holes and the editable program.

## Validation and reproduction

```sh
cargo build --release -p mesh-cli
python3 artifacts/bent-hollow-tube/driver.py
python3 artifacts/primitive-constructors/driver.py
cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Drivers retain JSONL commands/responses and refuse to overwrite existing attempt
evidence. They are deterministic API controllers, not live-model success benchmarks.
See verification (`artifacts/bent-hollow-tube/verification.md`, archived) and the
tube report (`artifacts/bent-hollow-tube/report.json`, archived). Matched lofts and bounded
convex-input Booleans are now available in [solid modeling](solid-modeling.md).
Closed-path transport, automatic sampling, mitered elbows, general concave-input
Booleans and exact curved geometry remain future work.
