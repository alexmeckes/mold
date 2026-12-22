# Articulated game assets

This milestone adds attributed region edits, bounded prismatic fillets, nonplanar
disk UV charts, UV diagnostics, rigid joints and animation clips. Modeling still
uses CPU planning with the configured recipe executor. Derived UV inspection,
assembly posing, collision and GLB export are CPU utilities. Optimization is paused.

## Region editing

`game::extract(mesh, faces, RegionCap::Open)` returns a validated mesh without
changing the source. It retains selected face/vertex IDs, material, shading,
explicit quad diagonals, UV0, optional UV1/colors and surviving seam/crease metadata.
The JSONL `extract_region` request resolves a current named face selection and
returns the extracted mesh. Only the explicit `open` cap policy is supported.

The game edit variants are available through ordinary selection transactions and
parameterized program `game` edits:

| Edit | Behavior and limits | Output face roles |
| --- | --- | --- |
| `duplicate_region` | Copy 1..4096 selected faces by a finite nonzero offset; retain originals. New IDs retain parent provenance and attributed corners. | `faces`, `duplicated` |
| `separate_region` | Copy and displace the selection, then remove the original selected faces. Shared boundaries become open; there is no automatic capping. | `faces`, `separated`, `remaining` |
| `cut_region` | Split selected simple convex planar faces by a plane. Insert each new boundary vertex into all incident neighboring faces, interpolating each face's own UV/color chart. | `faces`, `negative`, `positive`, `conformed` |
| `connect_corners` | Split exactly one simple convex planar face using two distinct nonadjacent zero-based corner indices. | `faces`, `connected` |

`cut_region` retains both sides and creates no cap or separation. Affected neighbors
must also be simple convex planar faces. UV1 and color interpolation is linear in
boundary edge position. Splitting preserves material/shading and inherited boundary
seams/creases; replacement planar faces have no stored quad diagonal. The cut must
cross a selected face interior. Its near-plane feature bound is `1e-7` times the
largest selected boundary edge; ambiguous nonzero distances within that bound
reject rather than move the plane. Arithmetic roundoff within `1e-12` of that edge
scale, plus a double-precision dot-product audit bound, is treated as on-plane.
Unrelated distant geometry does not set this tolerance.

Displaced regions that overlap retained geometry reject. Invalid selections,
nonplanar/concave cutting faces, collapsed intersections and invalid represented
geometry reject before document publication. Ordinary game operations retain their
16384 source vertex/face and general validation budgets.

## Multiple prismatic corner fillets

`GameOperation::PrismaticFillet` (program edit `prismatic_fillet`,
`SelectionOperation::PrismaticFillet`)
accepts 2..32 unique parallel longitudinal edges with disjoint endpoints, a positive
finite trim `width`, and 1..16 circular-arc `segments`. `width` is a setback along
incident profile edges, not a universal radius independent of corner angle.

The complete input must be one closed convex prism: two planar caps perpendicular
to the selected axis, with planar sides parallel to that axis. Adjacent profile
corners may share side faces and caps. Edges are processed in sorted ID order;
neighboring trims cannot consume overlapping portions of the retained straight
sides. Materials, corner charts and provenance use the existing attributed bevel
transfer. Unsupported spatial three-edge corner blends and conflicting junction
attributes reject. Output roles are `faces`, `fillet` and `modified`.

## Connected curved UV charts

`Edit::UnwrapDisk { channel, padding }` (`unwrap_disk` in JSON) accepts UV channel
0 or 1. Existing seams and selection boundaries define charts. Unlike
`unwrap_charts`, this operation does not split at every surface bend. A longitudinal
seam opens a cylinder or curved cable into one connected disk chart. Closed shells,
annuli and charts with multiple boundary loops need additional explicit seams.

Each chart is triangulated using the stored quad diagonal where present. A convex
circular boundary uses the original 3D boundary edge lengths to place its vertices;
interior UVs solve a uniform positive harmonic system. This is a Tutte-style disk
map, not LSCM, an angle-preserving unwrap or a low-distortion guarantee. The boundary
start/order follows persistent corner IDs. There are no user-selected anchor pairs.
The circular boundary fixes translation, rotation and scale for the solve.

The selection allows 1..2048 unique live faces and at most 2048 derived triangles;
a solve chart allows at most 512 corner-graph vertices. Gaussian elimination uses
partial pivoting, a `1e-12` pivot bound and `1e-9` normalized residual audit.
Nonmanifold charts, inconsistent winding, singular systems, triangles with normalized
signed double area at most `1e-12`, and folds/collapses after f32 conversion reject.
Charts are placed in deterministic square cells, with `padding` in `[0, .25)` and
strictly less than half a cell. This makes no packing-efficiency or uniform texel
density claim. Geometry, the other UV channel, material, shading and colors remain unchanged.
The direct unwrap helper retains seam flags; the public game planner additionally
marks new discontinuities in UV0 or UV1, including a changed selection boundary,
and does not clear existing seams. Set density afterward when needed.

Legacy `unwrap_pack` keeps its per-face behavior; `unwrap_charts` keeps connected
coplanar grouping. Existing saved programs do not silently switch algorithms.

## Read-only UV diagnostics

The JSONL request is:

```json
{"command":"uv_diagnostics","selection":"handle_faces","channel":1,"texture_size":[1024,1024]}
```

The Rust entry point is
`game::uv_diagnostics::inspect(mesh, faces, channel, texture_size)`. It reports:

- Per-triangle represented world area, signed UV area, minimum/maximum singular
  stretch from the world tangent plane into UV coordinates, and area-based density
  `sqrt(pixel area / world area)`.
- Actual positive-area triangle intersections from convex polygon clipping. Shared
  edges/vertices and overlapping bounding boxes alone do not count as overlaps.
  `first` and `second` index the report's triangle array; each triangle
  also identifies its source face and zero-based triangulation index within it. Overlap areas at or below
  `1e-10` of the smaller triangle area are excluded as numerical contact.
- Per-chart UV bounds, summed UV area, bounds fill ratio, summed area clipped to the
  unit tile and density minimum/maximum/ratio, plus selection-wide density range.

Chart grouping respects seams and exact shared-edge UV continuity. The bounds fill
ratio and unit-tile area **sum triangle area with multiplicity**; they are not union
coverage or packing-efficiency measurements. Overlaps are reported separately.
Mirrored triangles retain negative signed area. Degenerate UVs produce zero density
and absent stretch; a zero density minimum makes the density ratio absent. Texture
dimensions are 1..65536 per axis. The same 2048-triangle bound limits pairwise checks.
No wrapping, texture sampling, texture resolution recommendation or automatic repair
is inferred. Inspection does not mutate a document.

## Rigid hierarchy and clips

An articulated rig references the existing named assembly instances. It defines
exactly one link per instance, optional parent names and optional named joints.
There are at most 1024 links, 16 clips and 64 attached colliders. Missing parents,
cycles, duplicate names, nonunit axes and invalid rigid frames reject.

A `hinge` has a local unit axis and pivot; values are radians. A `slider` translates
along its local unit axis. Every joint has finite `min`, `max` and `default` values;
poses outside the interval reject. Bind transforms come from the assembly's rest
instance frames. Pose evaluation composes rigid parent, joint and child frames;
part meshes remain reusable and unchanged. Named sockets follow their instances.

Clips have 1..128 unique joint tracks and each track has 1..1024 strictly increasing
key times in 0..86400 seconds; all clips together allow 8192 keys. Scalar tracks use
`linear` or `step` interpolation and clamp to their endpoint values outside the key
range. Linear hinge intervals must rotate less than pi; add intermediate keys for
larger turns. Untracked joints use defaults. Attached explicit collision shapes
follow the posed instance frames; they are not fitted automatically.

`pose_assembly`, `sample_assembly_clip` and `export_articulated_glb` accept an assembly
manifest plus the rig. They are derived operations, separate from document edit
history. GLB retains reusable meshes, a rigid hierarchy, named joint/socket nodes
and animation channels. Joint metadata in extras is application metadata. Collision is available through
the pose API and portable rig definitions, and is not embedded as glTF physics. This is rigid articulation: no skinning,
inverse kinematics, dynamics, inter-instance collision prevention or automatic joint
fitting is provided. Use [modular asset contracts](modular-game-assets.md) for the
base part/socket, texture and collision formats.

## Verification

```sh
cargo test -p mesh-model --test curved_uv --test region_modeling --test prismatic_fillet
cargo test -p mesh-document --test curved_uv
```

The curved UV tests cover a straight cylinder, curved cable, stored warped quad
diagonals, exact other-channel retention, atomic topology/budget failures, true
triangle overlap and density inconsistency. The document test changes bounded
parameters, regenerates UV1 and checks native reopen equivalence.

The rigid model tests also cover a hinge followed by a slider and fixed child,
fixed hinge-pivot positions, rotated bind frames, ordered clip sampling, step
keys, limit/axis/reference/cycle failures and actual GLB channel data. The exporter
uses a constant rest/pivot anchor, an animated motion node and a mesh offset back
from the pivot. This preserves a hinge center between sparse keys; it does not
linearly interpolate the mesh node's curved translation path. Animation targets
use TRS fields, and no node combines a matrix with animated TRS. Initial export
`values` set the scene pose before playback; clip channels reset untracked joints
to their defaults, matching `sample_assembly_clip`.

### Independent engine import

The reproducible [small rigid fixture exporter](../crates/mesh-model/examples/articulated_fixture.rs)
and Godot verifier (`artifacts/articulated-game-assets/verify-godot.py`, archived) use an
isolated project beneath `artifacts/articulated-game-assets/verified/`. They never
open or modify another Godot project. The verifier imports the GLB through Godot,
instantiates its real scene/AnimationPlayer and samples the imported clip. Kernel
world frames and fixed pivot points from Rust are compared after the single Z-up
to Y-up conversion, with absolute tolerance 1e-4.

Collision is a separate sidecar in this check, not a glTF physics extension.
Explicit local convex points and attachment frames become Godot convex shapes
parented to the imported animated instances. Their posed world bounds are compared
with Rust collision output; after synchronizing physics, designated hit/miss rays
query the actual engine physics space. This verifies explicit attachment transforms
and the tested rays. It does not prove analytic curved collision, automatic fitting,
continuous collision prevention, or physics equivalence in every engine case.

The independent passing report (`artifacts/articulated-game-assets/verified/godot-independent/report.json`, archived)
records imported world-frame, fixed-point, attached-bound and oblique physics-ray
checks across five clip times. A separate
axis-parallel report (`artifacts/articulated-game-assets/verified/godot-axis-aligned/report.json`, archived)
retains an **observed mismatch**: at the 90-degree endpoint Godot returned no convex
ray hit where Rust reported the attached box, although both Godot scene and physics
server transforms matched Rust. The cause is unproven. This negative case is kept
alongside the passing oblique-ray evidence and is outside the engine-equivalence
claim. See each project's `verify.log` and the saved expectation files for exact
inputs. Full milestone evidence, including the crate fixture, is recorded separately
in the acceptance report (`artifacts/articulated-game-assets/verification.md`, archived).

The crate's controlled import uses `--disable-animation-optimization`, which sets
`optimizer/enabled=false` and `compression/enabled=false` on the generated
`PATH:AnimationPlayer` node's advanced import settings, then reimports. The
[Godot 4.7 importer source](https://github.com/godotengine/godot/blob/4.7/editor/import/3d/resource_importer_scene.cpp)
reads these settings from the AnimationPlayer node. Animation baking remains at
30 fps; this is a specified test configuration, not a promise of exact import of
arbitrary off-frame clip keys. The runner records its policy in `report.json` and
retains the generated `.glb.import` configuration.

With default optimization, the crate's authored half-second peak was removed and
nearby retained keys changed its imported motion. The
default-optimization failure report (`artifacts/articulated-game-assets/verified/godot-crate-default-optimization/report.json`, archived)
and track log remain available. Under the explicit policy, the
crate import report (`artifacts/articulated-game-assets/verified/godot-crate/report.json`, archived)
passes 15 imported world-frame, 5 fixed-pivot and 35 attached-collider-bound checks
across five times. The exporter was not changed to compensate for importer key
reduction. These records are distinct from the independent axis-parallel ray
mismatch described above.

```sh
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/articulated-game-assets/verified/crate/crate.glb \
  artifacts/articulated-game-assets/verified/crate/crate-expectations.json \
  --project artifacts/articulated-game-assets/verified/godot-crate \
  --disable-animation-optimization
```
