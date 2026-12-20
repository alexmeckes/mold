# Sampled path shaping

Named sampled paths complement the [cubic curve resources](curve-driven-modeling.md).
They provide distance-based trim/split, planar offsets, exact endpoint joining,
sampled circular corner fillets and deformation of existing mesh components.
Optimization remains paused. Discover each operation with `describe_operation`;
request schemas distinguish direct operations, program actions and program edits.

## Author and inspect paths

`define_path` stores explicit f64 Scalar points. `sample_curve_path` copies an
earlier open cubic resource's authored stations without changing its resolution.
`derive_path` creates an immutable derived path; `join_paths` concatenates two
paths whose oriented endpoints agree exactly. Definitions are local to the
program/body, must precede consumers, allocate no mesh IDs and have no mesh output
roles. All definitions validate even when unused. References cannot capture an
outer body's definitions. Ordinary mesh consumers retain checked f32 boundaries.

`inspect_program_path` takes `program`, `name` and optional `distances`. It returns
`report.points`, `report.length` and requested `report.samples` containing position,
tangent and distance. It is a CPU diagnostic and publishes no geometry. Distances
are sums of represented polyline chord lengths. Sampling a cubic does **not**
provide bounded-error analytic cubic arclength. At an interior station inspection
returns the incoming segment tangent; the last endpoint also uses its incoming
segment. Inspection preserves the authored f64 coordinates.

For a direct same-scope `define_clothoid`, explicitly pass
`parameterization:"ideal_clothoid_arclength"` to either inspection request.
The report then adds `parameterization:"ideal_clothoid_arclength"`,
returns the ideal input length and analytic position/tangent at each requested
ideal physical distance, including the exact endpoint. Original authored source
points remain unchanged. Up to 513 finite distances may be supplied in any order;
duplicates and caller order are preserved. Derived, joined, sampled and other
source kinds reject this mode. Omitting the option retains the sampled report
and diagnostics above. This reads the authored source; it does not verify a
published sweep or placed part's represented mesh. The SDK equivalent is
`doc.inspect_path(name, document_id=identity, revision=revision,
distances=[length, 0], parameterization="ideal_clothoid_arclength")`.

For a direct same-scope `define_arc`, choose
`parameterization:"ideal_arc_arclength"` on `inspect_program_path`,
`inspect_document_path`, or `asset_inspect_part_path`. This reports ideal length
`radius * abs(sweep_degrees).to_radians()` and analytic position and unit traversal
tangent at each distance, following the signed sweep in the authored plane.
Original sampled points and exact source endpoints remain unchanged. The same
513-distance bound, caller order, duplicate preservation and direct-source
restriction apply. Distances must be finite and exactly within `[0, length]`;
there is no clamping or target rounding. Existing source resolution and precision
guards still apply. Arc length must be finite and positive, and query placement
must preserve local offsets within the source's f64 precision bounds.

For example, author an arc with `radius:2`, `sweep_degrees:-90`,
`center:[0,0,0]`, `normal:[0,0,1]`, `start_direction:[1,0,0]` and
`segments_per_quarter:8`, then read its endpoint and start in caller order:

```python
report = doc.inspect_path("bend", document_id=identity, revision=revision,
    distances=[3.141592653589793, 0, 3.141592653589793],
    parameterization="ideal_arc_arclength")["report"]
```

The endpoint is `[0,-2,0]` with tangent `[-1,0,0]`. Asset-part inspection uses
part-local coordinates, independently of instance placement. The option is
read-only and does not change sweep, deformation, pattern or derived-path
chord-distance semantics.

Path definitions contain 2–513 stations. Chords and normalized directions must
exceed the fixed 1e-12 collapse bound; nonadjacent segment distance at or below
1e-12 rejects. Near reversals reject. The f64 geometric checks are bounded
numerical diagnostics, not exact-predicate or continuous-curve proofs. Dependency
resolution rejects after 4096 definition visits per resolution, including shared
branches, rather than allowing unbounded recursive recomputation.

## Shape a path

### Hanging cables

`define_catenary` fits a hanging cable between two anchors from its ideal
length and the direction of gravity. This example hangs a cable between level
anchors two units apart. Use the named path in `sweep_path_resources` with a
circular jacket profile to create the mesh.

```json
{"name":"route","action":{"kind":"define_catenary","start":[0,0,0],"end":[2,0,0],"gravity_direction":[0,0,-1],"length":2.350402387287603,"segments":48,"max_chord_deficit":0.00015}}
```

- Endpoints, gravity, length and the deficit limit accept Scalar parameters.
  Moving one anchor higher regenerates the sag in the plane spanned by gravity
  and the anchor displacement. Gravity sets the direction only.
- `length` is the ideal curve length in model units. The mesh follows straight
  chords between stations. `inspect_document_path` reports their measured sum.
  `max_chord_deficit` bounds the allowed shortfall in model units and must be
  positive. Increase `segments` when the measured shortfall exceeds this limit.
- Supply 2–512 intervals. A sweep can consume at most 64 stations, including
  both ends, so a swept cable can use up to 63 intervals. The horizontal span must be at least 10% of the distance between
  anchors. The ratio of slack to anchor distance must be at least `1e-8`, and
  the length can be at most twice that distance.

The [hanging cable workflow](../scripts/review_hanging_cable.py) lifts one
mount, changes the cable length, and measures the center and radius of every
jacket ring against an independently calculated hanging curve.

### Helix paths

`define_helix` creates an open path around the local Z axis. Use it as the
`path` of `sweep_path_resources` and define the wire or strip cross-section
separately. This ordinary program step uses a declared `pitch` parameter.

```json
{"name":"coil","action":{"kind":"define_helix","radius":0.5,"pitch":{"parameter":"pitch"},"turns":4,"segments_per_turn":12}}
```

- `radius` is the centerline radius. `pitch` is the rise per full turn.
  Radius, pitch, and turns are finite positive Scalars. Fractional turns are
  supported. The optional XYZ `origin` defaults to zero and sets the base of the axis.
- The first station is at `origin + [radius, 0, 0]`. The path rotates toward
  +Y as Z increases. Set `left_handed: true` to rotate toward −Y. Either hand
  finishes at `origin.z + pitch * turns`.
- Supply a literal `segments_per_turn` from 4 through 512, with at most 512
  intervals in the entire path. A fractional final interval ends at the
  authored turn. For a four-turn spring, 12 segments per turn yields 49
  stations and fits the sweep's 64-station limit. Sixteen yields 65 stations
  and is valid for path inspection but exceeds the sweep limit.
- Path inspection returns f64 stations and the sum of the chord lengths.
  Ordinary mesh coordinates must preserve transverse motion and increasing Z.
  The maximum XY rounding error is `2e-6 * radius` and maximum Z rounding error
  is `2e-6 * pitch`.

The [spring workflow](../scripts/review_helix_spring.py) sweeps a 12-sided
circular wire of diameter 0.10, caps both ends and edits the pitch. Build the
release CLI and run `python3 scripts/review_helix_spring.py` to reproduce it.

Compare the 0.30-pitch spring (`artifacts/helix-spring/compressed.html`, archived)
with the 0.45-pitch spring (`artifacts/helix-spring/extended.html`, archived).
The upper centerline endpoint rose from 1.20 to 1.80. The XY coordinates
of all 49 stations stayed fixed. The verification report (`artifacts/helix-spring/comparison.json`, archived)
includes the wire radius error at each setting and the executor comparison.
Use the editable program (`artifacts/helix-spring/program.json`, archived) to change the
pitch again, or import the extended spring GLB (`artifacts/helix-spring/spring.glb`, archived).

For a hollow hose with two socket ferrules, the [editable pitch
example](examples/helical-hose/dense-fixed-turns.json) retains 133 helical
design stations and sweeps 37. Changing pitch from 0.30 to 0.36 m per turn
updated all six annular cap planes. At the same 4.5 mm centerline tolerance,
also changing radius from 0.50 to 0.55 m required 67 stations and exceeded
the 64-station budget. The ferrule axes in this example assume 1.375 turns.

To change the **turn count**, the [fractional-turn hose
example](examples/helical-hose/fractional-turns.json) drives the positions of
two sampled walls with one parameter and closes their ends with quad bridges.
Its cap planes were checked at 1.375, 1.5 and 1.4375 turns with fixed radius
and pitch. Physical checks and native recovery (`benchmarks/agent-modeling/spring-discovery-development/helical-hose-transfer.json`, archived)

### Circular arc paths

`define_arc` creates an open circular centerline in a specified plane. This
ordinary program step uses a declared angle parameter in degrees.

```json
{"name":"bend","action":{"kind":"define_arc","center":[0,0,0],"normal":[0,0,1],"start_direction":[1,0,0],"radius":0.5,"sweep_degrees":{"parameter":"angle"},"segments_per_quarter":12}}
```

The center, normal, start direction, radius and sweep angle accept f64 Scalar
expressions. Supply a finite positive radius and finite nonzero directions.
The sampler normalizes both directions and requires the absolute dot product
to be at most `1e-12`. It projects the accepted start direction into the plane
and uses it as the initial radius direction. Positive angles follow the
right-hand rule about the normal. Angles of either sign are supported with
`0 < abs(sweep_degrees) < 360`.

`segments_per_quarter` is a literal integer from 1 through 128. Stations
follow a fixed angular grid. A partial last interval ends at the authored
angle. Extending a 90° arc to 135° keeps every original centerline station.
With a swept profile the inlet frame also stays fixed. The former outlet
becomes an interior section and uses the sweep's interior tangent rule.
Ordinary mesh coordinates must represent each station within `2e-6 * radius`
and each chord vector within `2e-5` of its length, preserving its direction.
The path supports up to 513 stations and the capped sweep accepts up to 64.

For a hollow elbow, define a circular outer profile and a concentric named
hole, then use `sweep_path_resources` with `capped: true`. Each end cap is an
annulus. Target `start_cap`, `end_cap`, `outer_walls`, or `hole_walls.bore`
on the sweep step when the hole is named `bore`. The
[coolant elbow workflow](../scripts/review_coolant_elbow.py) checks the
inlet geometry, wall diameters and a clear path through the triangulated bore.

Compare the 90° elbow (`artifacts/coolant-elbow-arc/elbow-90.html`, archived) and
135° elbow (`artifacts/coolant-elbow-arc/elbow-135.html`, archived). Both have a 0.50
bend radius, 0.20 outer diameter and 0.14 bore. The original 13 centerline
stations and all 32 inlet vertices matched exactly after the edit. The
verification report (`artifacts/coolant-elbow-arc/comparison.json`, archived) records
both executors. Use the editable program (`artifacts/coolant-elbow-arc/program.json`, archived)
to change the angle, or import the 135° GLB (`artifacts/coolant-elbow-arc/elbow.glb`, archived).

### Curvature transitions for tracks and guide rails

Use the ordinary program action `define_clothoid` to join a straight run to a
turn or to change between two signed curvatures. The result is a named path.
Several consumers can use the same route for their own profiles, offsets and
distance-based features. Author length in model units and curvature in inverse
model units. For a straight-to-circle transition in metres, the entry curvature
is zero and the exit curvature is the reciprocal of the circle radius.

```json
{"name":"track","action":{"kind":"define_clothoid","start":[-1,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":{"parameter":"exit_curvature"},"segments":48}}
```

Declare `exit_curvature` in the program parameters. A value of `0.3333333333333333`
turns toward a 3 m radius at the end. Positive curvature turns toward
`normal × start_direction`. Changing the signs reverses the turn. At physical
distance `s`, curvature is `k0 + (k1-k0)*s/length`, so the total heading
change in radians is `length*(k0+k1)/2`. This is the linear-curvature spiral
used in road alignment. [ASAM OpenDRIVE spiral geometry](https://publications.pages.asam.net/standards/ASAM_OpenDRIVE/ASAM_OpenDRIVE_Specification/v1.8.1/specification/09_geometries/09_04_spiral.html)

Stations are equally spaced in ideal arc length. Path inspection measures the
sum of the straight chords between those stations. The constructor also supports
a straight line and an open constant-radius arc. Give it 2–512 intervals, a
finite positive length and perpendicular nonzero frame directions. The maximum
absolute endpoint curvature times length may be at most 2π, and the same product
divided by the number of intervals may be at most π/16. Self-contact, unresolved
ordinary coordinates and excessive quadrature work reject the action.

The [editable guideway program](examples/clothoid-guideway/program.json) couples
this path to a rectangular rail section. On all three tested track shapes, its
49 source stations agreed with an independent arc-length integration within
4.83 × 10⁻¹³ m. The default sweep's worst corner missed its ideal position
by approximately 0.50 mm. Path and section measurements (`benchmarks/agent-modeling/guideway-development/curve-and-default-sweep.json`, archived)

For modular track whose cross-sections must stay square to the ideal curve,
set `station_frames` on the sweep that consumes the clothoid:

```json
{"name":"rail","action":{"kind":"sweep_path_resources","path":"track","profile":"section","up":[0,0,1],"capped":true,"station_frames":"analytic_clothoid"}}
```

Refer directly to the clothoid defined earlier in the same scope. Rust
recomputes the traversal direction at every authored station when you edit
length or curvature. The sweep carries its up direction between those axes.
Derived or joined paths have their own sampling and reject this frame mode.
Choose one frame source per sweep. Explicit endpoint directions and
`endpoint_frames` conflict with `station_frames`.

In the [three-pose track example](examples/clothoid-guideway/analytic-program.json),
the largest physical corner error was 0.067 μm with analytic station frames.
Measurements across all 49 rings (`benchmarks/agent-modeling/guideway-development/analytic-section-frames.json`, archived)

For a circular bend, use `station_frames:"analytic_arc"` on the sweep and
refer directly to a `define_arc` in the same scope:

```json
{"name":"elbow","action":{"kind":"sweep_path_resources","path":"bend","profile":"section","up":[0,0,1],"capped":true,"station_frames":"analytic_arc"}}
```

Rust evaluates every ring's traversal tangent at the original angular station,
including the exact fractional last interval. This keeps section planes square
to the authored circle when the final interval is shorter than the regular grid;
averaged neighboring chords can tilt the preceding ring. Positive and negative
sweeps in tilted planes retain their authored positions. Source points, ordinary
precision bounds, both-adjacent-chord forward checks, frame transport, topology
and attribute guards remain in force. This option does not increase the 64-ring
sweep budget or resample the path. It rejects explicit endpoint directions,
`endpoint_frames`, and derived, joined, sampled or other source kinds. Omission
preserves existing sweep frames. Native recovery requires
`analytic_arc_station_frames_v1` and `sweep_station_tangents_v1`.

### Fit an open sweep to socket planes

For a mating connector, give the sweep the direction of travel at either end.
The section at that station lies in the plane perpendicular to the supplied
direction. For the 90° arc above, the inlet travels along +Y and the outlet
along −X. With a profile named `annulus`, the sweep step is:

```json
{"name":"tube","action":{"kind":"sweep_path_resources","profile":"annulus","path":"bend","up":[0,0,1],"start_tangent":[0,1,0],"end_tangent":[-1,0,0],"material":0,"capped":true}}
```

Each optional tangent is a finite, nonzero XYZ vector pointing forward along
the adjacent chord. Omit a tangent to use that chord's direction. The sweep
projects `up` into the first section plane before transporting the frame.
Use an up direction with a component in that plane to set the clocking of a
keyed profile. A sharp reversal between frames also rejects.

For a socket that follows a named `define_arc`, set `"endpoint_frames":"analytic_arc"`
on the `sweep_path_resources` step and omit both explicit tangents. Editing the
arc's sweep angle then updates both mating planes in the same edit. Negative
angles reverse the direction of travel. This mode requires the direct arc
resource so its signed sweep and plane are available during regeneration.

When using explicit tangents, update the outlet tangent in the same transaction
as the angle. For example, the 135° outlet direction is proportional to
`[-1,-1,0]`. The [socket workflow](../scripts/review_sweep_socket_frames.py)
measures every outer and bore corner against both intended planes. The
[angle-only workflow](../scripts/review_arc_socket_edits.py) exercises fractional
and clockwise bends and reopens the editable native document.

### Path edits

`derive_path.edit` selects one of these operations:

- `trim`: increasing `start` and `end` distances inside the sampled length.
- `split`: an interior `distance` and `side` (`before` or `after`). Use two
  definitions to retain both halves. A subsequent exact join keeps the split
  station, so it need not restore the original station count.
- `offset`: explicit plane `normal`, signed `distance`, `join` and `end` policies.
  Positive distance lies left of traversal about the normal. `miter` has an
  explicit ratio `limit`; `bevel` cuts outside corners and intersects supporting
  lines at inside corners. `butt` retains endpoint stations; `extend` adds
  nonnegative `start`/`end` distances along endpoint tangents. Collapsed, reversed,
  crossing or over-limit results reject.
- `fillet`: explicit plane `normal`, positive circular `radius` and 2–128
  `intervals` per corner. Each circular turn consumes `radius*tan(turn/2)` from
  adjacent segments. Combined neighboring cuts must fit strictly. Impossible
  radii reject; the tool never shrinks them. Output contains circle samples and
  straight segments, with chord-based lengths.

Offset and fillet require plane residual at most 1e-9; they do not project or
repair nonplanar inputs. Endpoints are never snapped to make a join succeed.

### Use a dense design path for a lower-resolution sweep

A path can store 513 stations. An open mesh sweep accepts 64. Use a separate
`derive_path` step to give the mesh its own station budget while keeping the
original path available to other consumers.

```json
{"name":"render_path","action":{"kind":"derive_path","path":"design","edit":{"kind":"simplify","max_deviation":0.001,"max_stations":64,"preserve_endpoint_chords":true}}}
```

Point `sweep_path_resources.path` at `render_path`. The example allows 1 mm of
centerline deviation when the model unit is a metre. `max_deviation` accepts a
finite nonnegative Scalar. `max_stations` is an integer from 2 through 513.
Both endpoints survive exactly in the authored f64 path. With
`preserve_endpoint_chords`, the second and penultimate source stations also
survive, retaining the original inlet and outlet directions for a sweep that
uses endpoint chords.

Simplification selects existing source stations in order. Each accepted chord
admits a continuous forward correspondence with the original polyline over
which distances stay within `max_deviation`. Rust also checks the ordinary f32
centerline against the original f64 source at the same tolerance. The bound
covers the two polylines. Jacket thickness, clearance and the ideal continuous
design curve require their own checks. If deterministic subdivision retains
too many stations, the error reports the count. A different subsequence might
still meet both limits. Inspect either path by name with `inspect_document_path`.

The cable workflow used 35 of 257 source stations in both poses. Its maximum
represented centerline deviation was 0.489 mm. Measured two-pose workflow (`benchmarks/agent-modeling/hanging-cable-development/dense-design-path.json`, archived)

## Consume paths

`sweep_path_resources` names a path and profile, `up`, `capped:true` and material.
It uses the direct `open_path_sweep` constructor, retaining the existing sweep
bounds (2–64 stations), hole handling, precision and intersection checks. Projected
up is local profile Y; interior ring tangents bisect neighboring unit chords.
Only capped sweeps are supported. The direct constructor additionally accepts
explicit twist degrees. Named outputs include caps, outer walls and named-hole
walls. There is no implicit station reduction to meet a consumer's smaller budget.

`path_repeat_resource` uses the existing repetition controls against a named
sampled path. Its count-checked target contains complete face components. The
existing 2–257 path-station and copy-count bounds remain; copies do not weld.

`path_deform_resource` edits complete count-checked face components. The direct
`path_deform` and selection wrapper take an explicit path. Parameters specify
`anchor`, `source_forward`, `source_up`, `target_up`, `source_domain` and
`length_policy`. `stretch` maps that full longitudinal source domain onto path
length; `preserve_distance` preserves longitudinal distances from domain start
and requires the domain to fit within path length. Every selected vertex must
lie inside the unchanged source domain. There is no extrapolation or automatic
source-domain expansion.

Deformation transports piecewise segment frames with minimal rotations. Interior
knots use the outgoing segment frame, while the final endpoint uses the incoming
frame. This is deliberately different from inspection's incoming tangent and
sweep's averaged ring tangent. Transverse coordinates remain in the transported
source frame; stretch affects the longitudinal coordinate only. This is sampled
mesh deformation, not a smooth continuous bend or an isometric deformation.

Topology, vertex/edge/face IDs, corner UV0/UV1/colors, material/shading, seams and
creases are retained. Output roles are `faces.target`, `vertices.target` and
`edges.target`. Geometry must satisfy existing polygon planarity or explicit fold
rules, transported triangle orientation and full composed-mesh validation. The
operation does not add subdivisions or silently triangulate warped polygons;
prepare suitable source topology explicitly. At most 65536 selected faces and
513 path stations are supported.

## Execution and recovery

CPU code plans topology/frames and checks geometry. The configured executor
constructs final recipes, followed by full publication validation. The GPU path
has no silent CPU fallback. Native checkpoints containing these operations require
`path_shaping_v1`, including program definitions, history and request ledgers.
Invalid operations reject atomically. Existing preview, replay, regeneration,
undo/redo and current-state checkpoint rules apply.

## Verified service corridor

The retained workflow (`artifacts/path-shaping/README.md`, archived) passes baseline and
changed variants on explicit CPU reference and actual Apple M5 Pro / Metal with
exact meshes, IDs, assemblies and GLB bytes. The
[program fixture](examples/path-shaping/program.json) composes exact endpoint
joining, radius-controlled circular samples, offset rails, distance-based openings
and an existing ribbed panel deformed along the same named path. Its parameter
edit changes radius 0.75 to 1.0 and opening width 0.6 to 1.0; the unrelated part
retains exact geometry and attributes under fresh allocation IDs.

Independent f64 station checks use a fixed 1e-12 bound. Every mesh vertex and
closed-shell volume passes the unchanged 0.0002 bounds, with maximum errors
3.888252408046355e-6 and 9.844870284547724e-7 respectively. The 200-vertex,
396-triangle panel retains its rib detail and topology/attributes. The final
assembly's sampled world-Z conduit/rib gap is 0.02000000700354576 for an authored
0.02 separation; this is not a general collision-clearance check.

The frozen run verifies 948 source hashes and its executable hash, preview/replay,
regeneration, undo/redo, current-state native recovery and GLB export. Focused CPU,
CLI/native and actual GPU tests pass, as does quick integration with 317 Python
tests, strict workspace Clippy, formatting, release build and reference smoke.
Earlier presentation overlap and failed checks remain recorded separately.

Visual review was unavailable because local browser use is disabled in Work
settings; no visual acceptance is claimed. The full workspace runtime suite was
not rerun. No welded-contact, continuous-curve or performance result is claimed.
