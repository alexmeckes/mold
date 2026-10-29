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

Path definitions contain 2–513 stations. Chords and normalized directions must
exceed the fixed 1e-12 collapse bound; nonadjacent segment distance at or below
1e-12 rejects. Near reversals reject. The f64 geometric checks are bounded
numerical diagnostics, not exact-predicate or continuous-curve proofs. Dependency
resolution rejects after 4096 definition visits per resolution, including shared
branches, rather than allowing unbounded recursive recomputation.

## Shape a path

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

The [retained workflow](../artifacts/path-shaping/README.md) passes baseline and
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
