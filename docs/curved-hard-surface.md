# Curved hard-surface modeling

The curved hard-surface tools add fractional crease refinement, bounded Bernstein
lattice deformation, vertex projection, local convex bevel networks and richer UV
authoring. These are owned CPU planning algorithms with configured recipe execution
and full represented-mesh validation before publication. Performance optimization
remains paused. They do not replace a general sculpting or unrestricted fillet kernel.

## Fractional crease refinement

`subdivide_semi_sharp` accepts complete vertex-connected face components and a finite
`decay` in `[0,1]`. It performs one Catmull–Clark-style refinement pass. A mesh edge's
normalized `crease` value in `[0,1]` blends the smooth edge mask with the sharp
midpoint mask. Vertex masks use the second and third strongest incident sharpness
for smooth/crease/corner blending. Boundary edges remain geometrically hard.
Inherited child edge sharpness is `max(0, parent_crease - decay)`; seam flags persist.

This is an explicit normalized fractional policy, not the conventional unbounded
"number of sharp subdivision levels" convention, and not an infinitely sharp
limit-surface evaluator. `decay: 0` retains the normalized value. The existing
`subdivide` operation still accepts binary creases only; old programs retain that
behavior. Corner channels use the existing per-face subdivision interpolation.
Holed faces require explicit tessellation. Source/output entity budgets and the
source-edge-relative `1e-5` f32 rounding audit still apply. As with binary refinement,
the CPU planner evaluates bounded affine stencils in anchored f64 arithmetic,
rounds each target once, and publishes audited literal position recipes through
the configured executor. This avoids accumulated f32 weighted-sum error without
relaxing the original source-edge or coordinate conditioning bounds.

Program and selection edits use:

```json
{"kind":"subdivide_semi_sharp","decay":0.25}
```

## Lattice deformation

The `deform` operation's `lattice` variant has finite `min`/`max` bounds, a
`resolution` with 2..5 controls per axis, an absolute `control_points` array and
`outside: "reject"` or `"keep"`. Controls are indexed x-fastest, then y, then z.
Each absolute control is compared with its canonical f32 rest-grid coordinate;
its displacement is interpolated with tensor-product Bernstein weights. Supplying
the canonical rest grid gives exact identity. Bounds/control coordinates must lie
within `1e6`; each lattice extent must be in `[1e-6,1e6]`. The selected complete
components allow at most 4096 vertices and the source at most 8192 faces.

The algorithm bounds every displacement derivative using neighboring control
vectors. A maximum absolute derivative row sum strictly below `0.95` is required.
This conservatively certifies an injective, orientation-preserving continuous
FFD field on the box. It is a sufficient bound and can reject some valid larger
deformations. `outside: keep` additionally requires all boundary controls exactly
at their canonical rest positions, making the field continuous with the identity
outside. `outside: reject` rejects selected vertices outside the box.

The output polygon mesh samples the field at its vertices and linearly interpolates
its triangles. The continuous-field certificate is not a claim that each polygon
is the exact curved image of its original surface. Affected ordinary quads gain an
explicit diagonal; other ordinary polygons must remain valid planar polygons.
The result also undergoes mesh/intersection validation and an extent-relative
`2e-6` f32 position audit. IDs, UV channels, colors and material assignments survive.

## Vertex conforming

`conform` projects complete selected source components onto an immutable target
mesh, using `projection: {"kind":"nearest"}` or a forward directional ray. It
accepts 1..1024 unique source vertices, at most 8192 source faces and 1..2048 target
triangles. `max_distance` is finite in `(0,1e6]`; `offset` is finite within `1e6`.
The source and target selections must be disjoint in the document interface.

The offset follows the oriented hit triangle's normal, not a smoothed vertex
normal. At a shared edge or vertex, neighboring triangles can have different
normals. Exact distance ties use the query's canonical face/triangle ordering;
nearby unequal hits can choose different sides. A nonzero offset is therefore
discontinuous across such features: tiny input rounding can produce a visible
normal-offset jump. No perturbation-stability certificate is claimed. Avoid
sampling ambiguous features (or use zero offset) when reproducible side selection
matters; a smoothed-normal offset would require a separate public policy. `miss: "reject"` aborts when any projection has no hit within the distance;
`miss: "keep"` leaves those vertices unchanged. The distance bounds the original
vertex-to-hit distance, before offset. The f32 output audit uses `2e-6 * max(max_distance, abs(offset))`.
Hit triangles with zero or nonfinite cross-product normal magnitude reject.
Affected quads gain explicit diagonals; full represented output validation rejects
invalid geometry and self-intersections. Source corner attributes stay on the source: target colors,
UVs and materials are not sampled.

This projects vertex samples. It does not certify a whole polygon's distance to
the target, an offset shell's thickness, continuous clearance, or a closest-point
map between complete surfaces. Tessellate sufficiently for the intended shape.
A parameterized program edit can resolve a named target output:

```json
{"kind":"conform","target_selection":"target.faces","projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":2,"offset":0.02,"miss":"reject"}
```

## Local convex bevel networks

`local_bevel` accepts a connected network of 1..64 unique edges, positive finite
setback `width`, and 1..16 profile `segments`, with at most 512 edge/profile planes.
The affected complete component must be a closed convex polyhedron with simple
planar faces, at most 256 vertices and 512 faces. The selected-edge vertex
neighborhood may not contain protected seams or nonzero creases. Outward support
planes are audited with a component-relative `1e-7` bound. Dihedral normal cosine
must be in `[-.98,.9999)`; nearly coplanar/extreme angles reject.

Circular cross-section cuts meet at intersections of incident halfspaces. The
shared spatial corner is a watertight convex miter, not a spherical or rolling-ball
corner patch. Width must not reach a non-endpoint original vertex; overlapping or
unsupported cuts reject. This extends beyond longitudinal prism corners, while
remaining restricted to convex polyhedral components. The prismatic fillet and
older orthogonal fillets remain separate operations with their existing contracts.

Original faces retain interpolated own-face UV0 and corner channels where clipping
inserts vertices. New bevel patches use their explicit profile charts. Uniform parent shading is
inherited by the shared-ancestry planner; mixed parent shading defaults new patches
to smooth shading. Junction
attribute compatibility is conservative: authored UV1/colors on the incident faces
must satisfy the constant/agreement contract; conflicting charts reject rather than
invent a blend. New profiles preserve source ancestry and expose `faces`, `bevel_faces`
and `modified_faces` face roles. The implementation caps a bevel boundary at 64 corners
and output at 4096 faces/8192 intermediate vertices, with a width-relative `1e-5`
f32 rounding audit.

```json
{"kind":"local_bevel","width":0.04,"segments":4}
```

## Pinned conformal UV authoring

`conformal_uv` starts from existing positive, nonoverlapping UV0 or UV1 disk charts.
It preserves seam-bounded connectivity, explicit quad triangulation and the other
UV/color/material channels. It does not cut a closed surface or choose seams. The
selection accepts 1..2048 unique faces and at most 2048 derived triangles. Each
least-squares conformal mapping (LSCM) chart has at most 256 corner-graph vertices.

Pins are one-solve constraints, not persistent metadata. Each pin has `face_index`,
`corner` and `uv`; the face index addresses the **canonical sorted selected face
order**, and corner addresses that face's stored boundary. The contract is stable
under selection permutation, not under arbitrary topology/order changes. Count and
semantic selection constraints remain necessary in regenerated programs. Targets
and output must remain finite within `1e6`. At most 128 explicit pins are allowed;
each chart needs at least two distinct pinned nodes with distinct UV positions.
Conflicting pins on two corners sharing one chart node reject. With an empty pin
list, each chart's first canonical boundary node and the node halfway around its
deterministic boundary walk retain their original coordinates. Anchor identities
do not rank near-tied floating distances; their existing UV positions must differ.

The triangle Cauchy–Riemann least-squares system uses pinned normal equations with
partial pivoting, a relative pivot cutoff of `1e-12` and a `1e-7` gradient
residual audit. Closed/holed/nonmanifold charts, degenerate/folded f32 output and
positive-area selected-triangle overlaps reject atomically. A solvable chart is not
guaranteed a universal low-distortion map; difficult constraints can reject.

The direct Rust helper returns a `ConformalReport`: `before_energy` is actual
original UV energy; `constrained_baseline_energy` changes only pinned targets;
`after_energy` measures the represented f32 solve result. Solve energy may not
exceed the constrained baseline beyond `1e-8 * (1 + baseline)`. Moving pins can
intentionally raise energy relative to the original UVs, so the two baselines must
not be confused. The original UV diagnostics remain the way to compare local
singular stretch, density variation and overlaps before/after a solve. Energy is
a conformality objective, not a density or packing metric.

```json
{"kind":"game","edit":{"kind":"conformal_uv","channel":0,"pins":[]}}
```

## Chart stitching and density-aware atlas placement

`stitch_uv` addresses a shared physical edge using sorted selected `face_index`
and its starting `corner`. Both incident faces must be selected and belong to
different current charts. The addressed chart stays fixed; an orientation-preserving
endpoint similarity translates, rotates and scales the opposite chart. Both edge
endpoints become exactly equal in the chosen UV channel. The operation rejects
zero-length UV edges and resulting selected overlaps/folds. The chosen seam clears
only when **both authored channels** are exactly continuous across the edge; UV1
may be absent on both sides. A remaining discontinuity in the other channel rejects
rather than silently clearing a protective seam. Other seams/creases persist.

```json
{"kind":"game","edit":{"kind":"stitch_uv","channel":0,"face_index":0,"corner":1}}
```

`pack_uv_density` normalizes each chart's area-based pixels per world unit, then
uses deterministic canonical-chart-order shelves to translate the charts into the unit
atlas. `texture_size` has dimensions 1..65536; `padding_pixels` is 0..32768; density
is positive and finite. Charts follow their minimum selected persistent face ID; near-equal heights do
not change their order under floating-point geometry rounding. Shelf fit decisions
still depend on represented chart sizes; this is not a global perturbation certificate.
Placement uses no chart rotation and no hidden global
rescale. An atlas that cannot fit at the requested density rejects. This is explicit
atlas authoring, not a packing-efficiency or runtime-performance claim.

Density uses the square root of chart pixel area divided by represented world
area. A chart's represented area-based average must match the target within relative
`1e-5`; an unrepresentable request rejects after f32 rounding. Individual triangles can still
have different density due to distortion. Packing does not repair that distortion.
It transforms earlier pin positions because pins constrain their solve operation,
not all future edits. The other UV channel remains unchanged.

```json
{"kind":"game","edit":{"kind":"pack_uv_density","channel":0,"pixels_per_unit":64,"texture_size":[1024,512],"padding_pixels":4}}
```

All three operations audit the **selected** triangles for overlap, using the
[diagnostics' bounded f64 clipping threshold](articulated-game-assets.md#read-only-uv-diagnostics),
not a whole-document/global-texture proof. Packing may separate overlaps between
initial independent charts, but an internally folded/overlapping chart still fails.
Helpers and public game plans mark newly created UV0/UV1 discontinuities at touched
boundaries. Stitching clears only the explicitly compatible addressed seam. Legacy
`unwrap_disk`, `unwrap_charts` and `unwrap_pack` retain their algorithms.

## Programs, persistence and a runnable example

Continuous controls, including lattice control positions, pin UV targets, density,
bevel width, projection offset and semi-sharp decay accept bounded program Scalars.
Directional projection components also accept bounded Scalars in program conform edits;
literal numeric vectors retain the same JSON syntax.
Native checkpoints advertise `curved_hard_surface_v1`; older capability sets cannot
claim the new operation payloads in current content, history or retained receipts.
Assembly/rig derivation remains separate from document edit history.

The [JSONL example](examples/curved-hard-surface.jsonl) creates a sheet, applies a
small Bernstein arch, unwraps/optimizes its curved chart and places it at fixed
pixel density. It then changes its bounded arch parameter and inspects UV quality:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/curved-hard-surface.jsonl
```

Use the API's `schema` and `capabilities` requests for generated syntax and current
semantic contracts. The source tests cover mask/decay behavior, field certificates,
projection misses and source attributes, convex corner networks, UV pin retention,
measured distortion reduction, stitching, rectangular texture density and atomic
no-fit/error cases. Their validation does not establish unrestricted surface modeling
or a performance advantage.

A standalone reviewer SVG can be generated from a mesh/native checkpoint and a
matching `uv_diagnostics` response:

```sh
python3 artifacts/curved-hard-surface/uv-review.py --mesh helmet.mesh.json --diagnostics helmet.uv.json --channel 0 --output helmet-uv.svg
```

The view colors diagnostic chart identities and each face's worst triangle stretch
ratio in normalized UV coordinates. It draws represented face boundaries and does
not rerun triangulation or certify overlap; the engine diagnostic report remains
the numerical evidence.

GLB tangent frames also undergo a unit/orthogonality audit. A narrow geometric
corner can make the f32 Mikk angle weight produce a zero vector despite positive
world/UV triangle areas. Non-normal-textured materials emit labeled deterministic
orthogonal fallback frames in that case; normal-textured materials reject. See
the [tangent finishing policy](modular-game-assets.md#uv-tangent-and-material-finishing).

## Bounded bevels on nonconvex prismatic neighborhoods

`prismatic_bevel` accepts 1..32 unique interior edges with disjoint endpoints,
positive tangent-travel `width`, and 1..16 circular chord `segments`. The body need
not be convex: a convex corner removes material; a reentrant corner fills material
into a recess or bore. The same local circular construction handles both signs.
At a right angle, tangent travel equals circle radius. Other supported angles use
`radius = width * tan(smaller_cross_section_angle / 2)`.

Each selected edge must have trivalent endpoints, two simple planar side faces,
matching perpendicular cross-section rays at both ends, and perpendicular planar
end caps. End caps can contain named holes; their ring boundaries and names remain
intact. This supports longitudinal corners of rectangular openings and recessed
prismatic housings. It does not bevel the whole opening rim or support connected
edge chains, selected-edge junctions, arbitrary endpoint valence, rolling-ball
blends, or curved/nonplanar side faces. The smaller cross-section angle must be
approximately 11..169 degrees. The legacy `local_bevel`, `bevel_profile`, and
`prismatic_fillet` contracts retain their existing convex restrictions.

Edges are solved in sorted ID order against the current retained cross-section
segments. Width must be less than half each incident current cross-section edge;
this conservative bound rejects overlapping neighboring trims. Selected endpoint
neighborhoods cannot contain seams or nonzero creases. The full output undergoes
represented-mesh and intersection validation. Source input is unchanged on error.
The source budget is 8192 vertices and 8192 faces. Each new position uses a local
f64 displacement, an audited f32 literal (error at most `width * 1e-5`), and explicit
GPU materialization; affine stencils separately transfer corner channels.

Retained faces preserve material/shading and interpolate UV0, UV1 and colors from
their source chart. New strips use explicit UV0 charts and the lower-ID incident
side face's material/shading. Optional UV1/colors on strips must be absent on both
side faces or the same constant on both. Nonconstant end-cap channels are allowed.
New chart discontinuities become seams; remote surviving edge policies and face
IDs remain intact. Author new UV charts after beveling when the side channels
cannot meet this transfer rule. Output roles are `bevel_faces`, `modified_faces`,
and `faces` (their union). Native documents require `prismatic_bevel_v1`, including
when the operation is retained only in undo history or request receipts.

Selection/program edit:

```json
{"kind":"prismatic_bevel","width":0.04,"segments":4}
```

A rectangular profile with outer size `[8,6]`, named opening `[4,2]`, and extrusion
height `3` can select all four longitudinal opening corners with the count-checked
edge query below. Its narrow middle-height slab excludes cap edges.

```json
{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-2.01,-1.01,1.4],"max":[2.01,1.01,1.6],"mode":"intersects"}},"entity_kind":"edge","min_count":4,"max_count":4}
```
