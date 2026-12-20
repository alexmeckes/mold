# Reusable sampled curves and profiles

For trim/split/reverse definitions, closed curves, named-path repetition and named
section lofts, see [curve-driven modeling](curve-driven-modeling.md). The base
open-curve and profile contracts below remain unchanged.

Construction programs can define one authored cubic curve or planar profile and
reuse it in later steps. Definitions retain f64 Scalar expressions; editing a
shared parameter regenerates every dependent consumer. They do not allocate mesh
entities. These are program actions, not standalone mesh operations. Discover
request shapes with `schema` and `describe_operation`; the latter explicitly
identifies these program-only contracts.

To choose a cross-section, send
`{"command":"describe_operation","operation":"define_profile","detail":"compact"}`.
The `profile_shape.schema` object gives the accepted kinds and their fields for
both `outer` and `holes[].shape`. Resolve its local references against that
object. For instance, `circle` requires a center, radius and segment count.
The same geometry checks apply when a program evaluates the profile.

`define_curve` contains `spans`, each with four 3D `control_points` and a bounded
integer `segments` count. `define_profile` contains the existing `outer` shape and
named `holes`. `sweep_resources` references the defining step names through
`curve` and `profile`; its `spans` supply four 2D `scale` controls and four `twist`
controls per curve span, alongside `up`, `capped` and `material`.
`append_profile_resource` appends the referenced section as planar mesh geometry
for existing profile/extrusion workflows. References must name earlier definitions
in the same program scope. Forward, missing and wrong-kind references reject;
resource names are not global document assets or revision-independent entity IDs.
Nested body resources remain local and cannot capture definitions outside the
body. All definitions are validated even when unused. They count toward the
existing 128-step program limit.

The [complete example](examples/reusable-curves-profiles/program.json) defines two
straight cubic paths, a shared rectangular hollow section and a second solid
section. Two tubes share the hollow section; a solid sweep shares the first path.
A fourth sweep depends only on the other path and solid section. Count-checked
named face outputs drive vertex transforms that separate all four parts.
Changing `width` and `length` affects three consumers while leaving the fourth
consumer's coordinates, topology and attributes unchanged under fresh allocation
IDs. Native definitions preserve authored f64 Scalars; ordinary mesh consumers
lower evaluated controls through the existing checked f32 geometry boundary.

```sh
python3 scripts/verify_reusable_curves_profiles.py --mode both --out artifacts/local/my-reusable-resources
```

The driver freezes controls, source hashes and executable hash before native
requests. It checks independently evaluated polynomial station rings, rectangular
section dimensions, closed connected incidence and analytic hollow/solid volumes.
It uses the existing private preview, commit, replay, replacement regeneration,
live undo/redo, current-state checkpoint reopen and GLB recovery checks. Explicit
reference and actual GPU executors must agree exactly on mesh content, IDs,
assemblies and GLB bytes. Position and volume bounds stay fixed at 0.0002.
The retained passing report (`artifacts/reusable-curves-profiles/README.md`, archived)
records both variants on explicit reference and actual Apple M5 Pro / Metal,
exact executor agreement and unchanged unrelated content. Maximum section error
is 6.181222467205316e-8 under the fixed 0.0002 bound. Focused checks and quick
integration pass; the full workspace runtime suite was not rerun. Visual review
was unavailable because local browser use is disabled in Work settings. No
visual acceptance is claimed; both GPU viewers and GLBs are retained.

Curve inspection uses the read-only `inspect_program_curve` command with
`program` and definition `name`. It reports CPU f64 samples, unit tangents and
sampled polyline length without allocating entities or publishing mesh changes.
The GPU integration test additionally uses one nonplanar cubic shared by the
hollow and solid consumers; it checks an exact authored midpoint and exact
reference/GPU mesh agreement.

Curves allow 1–16 spans, 2–128 intervals per span and at most 512 total
intervals. Paths are open; adjacent spans need equal endpoints and aligned
tangents. Authored endpoints and per-span scale/twist joins must match exactly
before f32 lowering. Both authored and lowered curve samples are validated.
Sampled tangent turns must remain below 90 degrees. These are sampled
checks, not continuous-curve regularity proofs. `up` projects onto initial profile
X for `sweep_resources` (the legacy `sweep` uses local Y). Mesh construction keeps
the existing sweep frame, profile precision and
self-intersection guards. These resources do not introduce adaptive tessellation,
analytic surfaces, persistent dependency editing outside program replacement,
repetition along curves or collision guarantees. CPU topology planning and
validation surround GPU recipe execution. Optimization remains paused.


## Keep a texture mark on the same ring

On an open cubic `sweep_resources` action, set
`"side_v_policy":"station_index"` to pin a material stripe to a sampling ring as
the curve bends. Direct and inline `multi_sweep` take the same field inside
`params`. For a sweep with 24 total intervals, ring 6 gets V = 0.25. Intervals
are counted across all spans, with each shared ring counted once. Both outer
walls and the walls of named holes use the same longitudinal V.

The default `chord_distance` places V in proportion to the accumulated chord
length. Choose it when a stripe should follow the relative distance traveled
along the edited path. Ring-index mapping suits a fixed sampling layout.
Changing the segment counts changes which rings partition the texture. U follows
the profile perimeter, and each cap uses the profile's own UV coordinates.

## Bend and taper a keyed furniture leg

The [editable furniture leg](examples/keyed-furniture-leg.json) uses a six-corner
profile. Its off-center notch makes a flipped or rotated section visible. The
curve defines the spine. Four pairs of scale controls narrow the section, and
four twist controls turn the key as it travels along the spine. The sweep
constructs the section frames at all 25 rings.

Load the fixture as a `define_program` transaction. Changing `bend` from
`0.6` to `1.0` moves the tip 0.4 model units sideways while keeping the
mounting section fixed. A separate `width` edit changes the cross-section
dimensions. The workflow report (`benchmarks/agent-modeling/keyed-leg-edit-development/physical-workflow.json`, archived)
records independent corner and dimension checks for all three shapes and
matching represented meshes on the reference and wgpu executors.
