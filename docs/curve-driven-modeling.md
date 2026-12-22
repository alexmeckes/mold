# Curve-driven modeling

Programs can derive editable cubic paths, sweep closed cubic paths, repeat selected
parts along named paths and loft between named profiles. These extend the
[reusable curve and profile resources](reusable-curves-profiles.md). Discover the
current shapes with `schema` and `describe_operation` before creating requests.
These are program actions or program edits; resource names address earlier steps
in the same scope and never generated mesh IDs. Optimization remains paused.

`derive_curve` names an earlier `curve` and an `edit`. `trim` uses `start` and `end`
addresses of the form `{ "span": 0, "t": 0.4 }`; `split` uses `at` and `side`
(`before` or `after`); `reverse` reverses traversal. Trims and splits evaluate
De Casteljau subdivision in authored f64 arithmetic. Partial spans retain their
explicit interval count. Domains must be ordered and nonempty. A closed path can
be reversed, or trimmed/split into an open nonwrapping domain. These operations
do not search for intersections or choose a physical trim distance.

`define_closed_curve` uses the same cubic span controls as `define_curve`, with
an exact closing endpoint and aligned closing tangents. `closed_sweep_resources`
names its `curve` and `profile`, an `initial_up`, integer `twist_turns` and material. The closed consumer keeps the legacy bounds:
3–64 distinct sample points, at most ten full twist turns in either direction and
at most 90 degrees of authored twist per sampled path interval.
As in the legacy polyline sweep, `initial_up` defines local profile Y and ring
tangents bisect adjacent unit sample chords; open `sweep_resources` instead uses
profile X and cubic derivatives. Its transported frame closes with distributed
seam correction, and the final
interval reuses the first ring’s vertex IDs. The constructor emits a closed tube
without caps. Closure is sampled polygonal geometry, not an analytic surface.
Self-intersection and precision guards still apply; a closed curve does not imply
that every profile width is feasible.

The program edit `curve_repeat_resource` names a curve and supplies the existing
curve-repeat controls under `params`, omitting the explicit `path`. Select a
complete source part with a count-checked face target. Distribution measures the
sampled polyline: `Count` distributes copies evenly between physical start/end
margins; `Spacing` uses a physical increment. `Transported` aligns source forward
and up axes using the sampled segment tangent and transported up. Copies are
separate components; this does not weld them to a rail or certify clearance.
The legacy copy-count and sampled-path limits still apply.

`loft_resources` supplies ordered `sections`, each naming a profile and its
`origin`, `axis_u`, `axis_v` and optional `seam_offsets`. It uses the existing loft
geometry contract, including compatible profile topology and section frames.
Changing a shared profile regenerates every consumer. Named resources retain
f64 authored expressions until the ordinary checked f32 mesh boundary. Definition
validation, local scope, forward-reference rejection, transaction atomicity and
regeneration rules are inherited from reusable resources. Native recovery of
these additions requires `curve_driven_modeling_v1`.

The [editable walkway fixture](examples/curve-driven-modeling/program.json) uses
one curved path for a swept deck, handrails, repeated rectangular posts and
repeated tapered supports lofted from two named sections. One handrail has an
opening made by a trim and split; its second segment reverses the derived path.
A four-span closed cubic ellipse supplies a separate curb/seal. An unrelated
straight sweep tests unchanged content after editing the shared bend and rail
section. Parts are staged away from the construction origin immediately and
restored to presentation positions through the assembly manifest. Source geometry
uses Y as vertical; one exact rigid rotation maps `(x,y,z)` to `(x,-z,y)` for
every assembly instance, giving the repository viewer its expected Z-up model.
The GLB exporter’s existing root conversion then presents glTF Y-up. The verifier
checks every resolved frame against nearest-even f32 of unchanged authored f64
translations and the exact axis projection; this presentation transform
does not change source controls, geometry or the source-space oracle. All components
remain separate; apparent contacts are not welded joints or clearance claims.

```sh
python3 scripts/verify_curve_driven_modeling.py --mode both --out artifacts/local/my-curve-driven-walkway
```

The driver freezes authored controls, source hashes, binary hash and fixed 0.0002
position/volume bounds before its first native request. Its independent Python
oracle evaluates cubic stations and planar frames, checks trimmed endpoints,
repeat arclength spacing and rectangular orientation, checks a fixed longitudinal
rail-opening clearance and sampled vertical component gaps, integrates tapered support
volume and checks every closed-loop ring with no duplicate seam vertices. Mesh
incidence checks require oriented closed components and the expected Euler
characteristics. Deliberately displaced copies calibrate rejection. It also uses
private previews, replay, replacement regeneration, undo/redo, current-state native
reopening and GLB export checks. Reference and GPU runs require exact mesh content,
IDs, assembly and GLB agreement. The
retained passing report (`artifacts/curve-driven-modeling/README.md`, archived) records
both variants on explicit reference and actual Apple M5 Pro / Metal, with exact
mesh/ID/assembly/GLB agreement. Maximum position error is
7.735498286365328e-6 and maximum volume error is 2.3228323956236974e-6, within the
fixed 0.0002 bounds. The unrelated consumer remains exact under fresh allocation
IDs. Final focused GPU tests, 311 Python tests and quick integration pass; the full
workspace runtime suite was not rerun. Visual review was unavailable because local
browser use is disabled in Work settings; no visual acceptance is claimed.

The GPU integration test [curve_driven.rs](../crates/mesh-gpu/tests/curve_driven.rs)
exercises all new consumers and shared edits on an actual adapter, plus a
nonplanar closed cubic path. GPU/reference equality does not replace the
independent geometric oracle. CPU planning and validation surround GPU recipe
execution; there is no silent CPU fallback and no performance claim.
