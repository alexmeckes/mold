# Coupled buildings and sloped sites

This extends the [cottage example](environment-cottage.md) with coupled authoring
controls and a native [assembly clearance inspector](assembly-clearance.md).
Optimization remains paused. Building recipes are a Python authoring layer that
emits existing Rust program and assembly inputs; `inspect_assembly_clearance` is
a new read-only Rust/JSONL API. There is no hidden Blender dependency.

## Controls and regeneration

```sh
python3 scripts/environment_building.py --schema
python3 scripts/environment_building.py --controls '{"width":7.5,"depth":5.5,"wall_height":3.26,"roof_pitch":0.65,"window_width":1.4,"window_spacing":4.6,"ground_dx":0.08,"ground_dy":0.04}'
```

The importable interface is `environment_building.recipe(controls)` or
`recipe(Controls(...))`; `controls_schema()` exposes the JSON shape. Units are
metres, Z is up and the front faces -Y. `wall_height` is measured above the level
floor; `roof_pitch` is rise/run; `window_spacing` is center-to-center. Unknown
fields, nonfinite values, out-of-range dimensions and overlapping window/door
layouts reject. Bounds are width 4–10, depth 3–8, wall height 2.4–5, pitch 0.2–1.2,
window width 0.6–2, window spacing 2–8, and each ground slope -0.2–0.2. Cross-field
constraints further restrict valid combinations. Explicit floor elevation must
not exceed 20 or undercut the derived minimum.

One set of controls determines wall sections, window openings and frames, gables,
roof panels and courses, fascia, ridge, chimney and door placement. The foundation
underside follows `z = ground_dx*x + ground_dy*y`; its top stays level at least
0.24 above the highest foundation corner. The foundation is a closed solid,
constructed from an orthonormal chart of the sloped plane. It does not tilt the
house or merely place a level box over uneven ground.

`environment_site.recipe(controls)` adds the tree and yard, shears the ground to
the authored plane, places upright props at their ground anchors, and derives
entry steps with a maximum 0.18 rise and 0.34 tread. Steps extend below the local
ground for support. This small site's bounds reject flights exceeding 12 steps
or leaving insufficient room for the approach stones. Stair treads intersecting
the ground at any corner reject. Props use anchor heights; this is not automatic
fitting of every rock or root to arbitrary terrain.

Recipes return named construction steps, named part selections, assembly
instances, materials and expected geometry. A generated program uses literal
values rather than native `set_parameters` expressions. Regeneration computes
a replacement program and a corresponding assembly manifest; the workflow uses
native prepare/commit, `replace_program`, undo/redo and reopening to verify the
document side. Manifests remain separate assets, so callers must retain the
manifest matching the published program. These files are not one atomic native
document-plus-scene transaction.

## Placement policy

The inspector operates on arbitrary named instance pairs, including multiple
placements of the same part. Exact predicates classify contact on the represented
f64 placed triangles and parity containment in supported closed solids. Minimum
surface distances are approximate. Uncertain comparisons stay null, not clear;
read the [contract and limits](assembly-clearance.md) before relying on a result.

The example tests all tree pieces against the two roof slopes and three wall
shell pieces with 0.05 minimum clearance. It tries an explicit ordered list of
three tree anchors and accepts the first fully clear result, updating all tree
instances with the same rigid shift and ground elevation. It also checks the
closed and 90-degree-open door against the remaining cottage parts with 0.005
minimum clearance. Intentional timber, fence and branch joints are not globally
classified as errors. This is bounded placement selection, not a packing solver,
whole-world collision certificate or continuous door-swing check.

## Reproduce the workflow

The [authored controls](examples/environment-building/controls.json) define three
fixed cases: baseline, resized with a steeper roof and wider/spaced windows, and
that resized building on a slope of 0.08 in X and 0.04 in Y.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_building.py --mode both --out artifacts/local/my-building-controls
python3 -m http.server 8000 --bind 127.0.0.1 --directory artifacts/local/my-building-controls
```

Open `http://127.0.0.1:8000/viewer.html` to compare the three cases and door poses.
`--mode reference` explicitly uses CPU construction; `gpu` requires an actual
adapter. Clearance inspection always runs on the CPU, including in Metal sessions.

The driver independently measures represented foundation corners/volume, level
floor, roof centerlines, window openings, doorway probes, sloped ground vertices
and step rises. It records every placement attempt, failed diagnostics, recovery,
GLB exports and CPU/Metal comparisons. Position tolerance is fixed at 0.0002 to
cover ordinary f32 source staging; it is not a change to kernel precision guards.
These fixtures do not resolve earlier high-precision modeling acceptance gaps.

See retained verification (`artifacts/environment-building/verification.md`, archived)
for actual outcomes and executor scope. The original cottage's retained evidence
is preserved, including the distinction between its doorway probes and the new
door/jamb contact diagnostic.
