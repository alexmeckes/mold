# Native Blender comparison for local modeling

The local modeling comparison suite runs real native Blender mesh operators in a separate
headless Blender process, then runs the same fixture inputs through the kernel's
explicit reference executor and actual GPU executor. It compares represented
geometry, oriented polygon topology and selected face/corner/edge fields without
using persistent IDs. Optimization is paused; this suite makes no timing,
performance, portability or agent-success claim.

The original [fixture definitions](../artifacts/local-mesh-modeling/blender-fixtures.json)
cover eleven small cases. The [topology-editing extension](../artifacts/topology-editing/blender-fixtures.json)
preserves those inputs and adds seven cases for face conversion, explicit-rail
vertex slide and local fan ripping. The [mesh-shaping extension](../artifacts/mesh-shaping/blender-fixtures.json)
preserves all eighteen and adds five native shrink/fatten and attached spin/screw cases.
Circularize and loop spacing are explicitly recorded as not compared against native
Blender and excluded from its native-match counts. The [driver](../scripts/blender_compare.py) uses the public
JSONL protocol; the [worker](../scripts/blender_compare_worker.py) imports `bmesh`
inside Blender. Blender is a verification dependency only. It is not a dependency
of the Rust kernel or document runtime.

## Composed modeling workflow

The composition suite (`artifacts/modeling-composition/blender-final/README.md`, archived) adds a
native **cut → bevel → directional shell → bend → finite subdivision** sequence.
Its [driver](../scripts/blender_composition_compare.py) tests scales 0.5, 1 and 2
with source rotations of 0° and 90°, producing six stages per case. All 36 native
cage-position/oriented-quad comparisons pass the existing absolute `2e-6` position
tolerance; the largest recorded coordinate error is about `4.77e-7`.

The retained historical suite compares the full-width interior after both
systems remove the outer end bands. The current driver also compares each
**complete, untrimmed bevel** first: topology and polygon-degree counts plus
bidirectional vertex, triangle-edge-midpoint and triangle-centroid distances to
the other represented triangle surface. These finite sample distances are not
continuous Hausdorff bounds. Native and kernel endpoint constructions differ;
this report does not require or claim their equivalence. The subsequent trimmed
sequence is a separate shared-interior composition check, with its exclusions
retained explicitly.
The shell uses native face-region extrusion and translation, matching authored
**directional** separation rather than Blender Solidify's normal offsets.
Simple Deform uses matched curvature and origin. Native Subdivision disables limit
projection (`use_limit_surface=False`) to compare one finite Catmull–Clark pass.
The complete native modifier stack is retained in each `.blend` checkpoint.

UV0 and seam differences are counted and pinned by stage; constant colors,
material, flat shading and zero creases must match. UV1 is absent in these fixtures.
Derived triangles differ after beveling, so equal cage positions and oriented
polygons do not establish equal represented surfaces on warped quads. This suite
also does not compare the kernel's custom branched profile generator against a
native Blender equivalent. See the separate
[composed profile workflow](modeling-composition.md) for its supported domain.

## Baseline and method

The recorded suites use **Blender 5.1.1, build `b70da489d7f4`**, with
`--background --factory-startup --disable-autoexec --threads 1`. It creates private
BMesh values and invokes their native operators. The shrink/fatten cases additionally
create a temporary object in that private background process, enter vertex edit mode,
and invoke the actual `bpy.ops.transform.shrink_fatten` transform with even offset
and proportional editing disabled. They remove that private object afterward. The worker
does not connect to, modify,
or save the user's open Blender session. It does not use the interactive Knife
UI. The straight knife baseline is explicitly `bmesh.ops.bisect_plane`, without
clearing either side, across a two-face patch.

Every source has the same right-handed coordinates, polygon winding and corner
fields in both systems. The fixtures use arbitrary consistent model units and Z
up. The driver imports OBJ coordinates/UV0, resolves current faces and vertices
from their complete boundaries and coordinates, and authors numeric material 7,
smooth shading, affine XY UV1 and constant RGBA `[0.2, 0.4, 0.8, 1]`. UV0 is XY
unless a fixture supplies explicit corner samples or independent charts. The
new forced-triangulation cases use non-affine UV0 samples. Selected new cases
author seam `true` and crease `0.625` on source edges to check inherited edge
fields, including both rip descendants. The worker authors the same BMesh fields. Its discontinuous shared edge receives the same seam as
the kernel's chart setup. Initial meshes must match represented vertex coordinates,
oriented polygons, corner samples and edge policies before the edit is assessed. Derived triangle
topology is recorded separately. Equal polygon boundaries and corner samples do
not establish equal implicit tessellation on a warped quad or equal non-affine
field interpolation over different diagonals.

For each accepted case, the driver requires:

- A bijection of vertices within absolute L-infinity coordinate error `2e-6`,
  followed by identical undirected edges and oriented polygon corner cycles.
  Persistent IDs, polygon starting corners and entity iteration order are ignored.
- Independent expected counts, area, algebraic signed volume, boundary edges
  and Euler characteristic, plus explicit bounds when supplied; no loose or
  over-incident edges. Area and signed-volume comparisons allow absolute error `2e-5`.
- Corner UV0, UV1 and RGBA values within absolute `2e-6` after mapping each corner
  to the same geometric face and vertex. Material and flat/smooth fields match
  exactly. Creases always match within `2e-6`.
- Exactly the declared field/seam differences for generated unit charts. UV0 and
  UV1 must differ on the same expected face set, every such kernel chart must be
  the unit square, and every expected side/rim perimeter must carry its seam.
  A missing seam or unexpected crease fails the comparison.
- Full raw mesh equality between actual GPU and explicit reference execution,
  including IDs, topology metadata and optional fields. The GPU process must
  report a real adapter and cannot substitute the reference executor.

The accepted fixtures have convex planar polygons, possibly with redundant
collinear boundary corners. Consequently fan triangulation gives independent
area/volume measurements without making a general polygon triangulator part of
the comparator. The runner rejects holes, nonconvex projected polygons, unbounded
coordinates and duplicate positions in this metric path. The controlled warped
source has an explicit kernel diagonal; its vertex/polygon/corner samples match
without implying matching native implicit triangulation. The native result's own
Blender triangulation is reported, while kernel subdivision rejects the input.

## Fixture coverage and classified differences

| Fixture | Native BMesh baseline | Expected geometry / classification |
| --- | --- | --- |
| Planar quad subdivision, 3 intervals | `subdivide_edges(cuts=2, use_grid_fill=True, smooth=0)` | 16 vertices, 9 quads, area 4; direct match |
| Adjacent triangle and quad subdivision, 2 intervals | `subdivide_edges(cuts=1, use_grid_fill=True, smooth=0)` | 12 vertices, 4 triangles and 4 quads, area 6; direct match |
| Individual inset of two adjacent quads, distance 0.25 | `inset_individual`, even offset, interpolation enabled | 14 vertices, 10 quads, area 8; UV/seam policy difference |
| Individual extrusion of two separate squares, distance 1, scale 0.5 | `extrude_discrete_faces`, followed by each cap's normal translation and center scale | 16 vertices, 10 quads, area `2(1 + 6√1.25)`, signed volume `14/3`; UV/seam policy difference |
| Dissolve a redundant collinear vertex | `dissolve_verts`, no face split or boundary tear | 4 vertices, 1 quad, area 4; direct match |
| Dissolve the interior edge between two coplanar quads | `dissolve_edges(use_verts=False)` | 6 vertices, 1 polygon, area 8; direct match |
| Dissolve a two-face region | `dissolve_faces(use_verts=False)` | 6 vertices, 1 polygon, area 8; direct match |
| Straight knife path across two quads | Native `bisect_plane` at `y=1`, no clearing | 9 vertices, 4 quads, area 8; direct match |
| Remove a noncollinear corner | `dissolve_verts` | BMesh changes area from 4.5 to 4; kernel rejects shape-changing removal |
| Dissolve across discontinuous UV0 charts | `dissolve_faces` | BMesh merges the faces; kernel rejects the chart discontinuity |
| Subdivide an explicitly warped quad | `subdivide_edges`, no smoothing | BMesh creates a nonplanar grid; kernel rejects the explicit warped selected face |

The topology extension adds these bounded cases:

| Fixture | Native Blender baseline | Independent expectation / classification |
| --- | --- | --- |
| Triangulate a quad on `zero_two` | `triangulate(quad_method='FIXED', ngon_method='EAR_CLIP')` | 4 vertices, 5 edges, 2 triangles, area 4; exact oriented triangle and corner match |
| Triangulate a quad on `one_three` | `triangulate(quad_method='ALTERNATE', ngon_method='EAR_CLIP')` | Same counts/area; the other forced diagonal and non-affine UV0 samples match |
| Join one explicit planar triangle pair | `join_triangles` restricted to its two faces, comparing seams/UVs/colors/materials | 1 quad, area 4; documented stored-versus-derived diagonal representation difference |
| Slide two boundary vertices on explicit rails, factor 0.25 | Native `translate` by `factor × (source target − source vertex)` | 1 quad, area 3, minimum X 0.5; corner/edge fields stay attached |
| Rip one boundary-to-boundary shared edge | Native `split_edges`, then translate only the selected-side endpoint copies | 8 vertices, 8 edges, 2 quads, area 7.5, Euler characteristic 2; fields and policies match |
| Rip one interior vertex fan in a 3×3 quad grid | Native `bmesh.utils.vert_separate` at the moved/retained fan frontier, then translate its selected-side copy | 17 vertices, 26 edges, 9 quads, area 8.75, Euler characteristic 0; fields and policies match |
| Join a protected seam | Native `join_triangles(cmp_seam=False)` deliberately ignores the seam | Native join succeeds; kernel rejects removal of the protected seam |

The mesh-shaping extension adds these cases:

| Fixture | Native Blender baseline | Independent expectation / classification |
| --- | --- | --- |
| Attached boundary quarter turn, +90 degrees, 4 segments | `bmesh.ops.spin`, no merging, no axial travel | 12 vertices, 16 edges, 5 faces, area `4 + 16 sin(π/16)`; UV/seam policy difference |
| Attached boundary quarter turn, −90 degrees, 4 segments | Same native spin with negative angle | Same counts/area, opposite signed Z sweep and algebraic volume; UV/seam policy difference |
| Attached screw, 360 degrees, 16 segments, axial travel 8 | `bmesh.ops.spin`, `dvec = axis * travel / segments`, no merging | 36 vertices, 52 edges, 17 faces, area `4 + 64 sin(π/16)`; separate terminal frontier and UV/seam policy difference |
| Symmetric cube shrink/fatten, distance +0.25 | Actual `bpy.ops.transform.shrink_fatten(use_even_offset=False)` | Angle-weighted unit normals; 8 vertices, 6 faces, area `24r²`, volume `8r³`, where `r = 1 + 0.25/√3`; direct match |
| Planar shrink/fatten, distance −0.5 | Same actual transform with signed negative distance | 4 vertices, 1 face, area 4, every Z coordinate −0.5; direct match |

The shrink/fatten fixtures explicitly select the kernel's `angle_weighted` mode.
The cube's equal face angles yield unit diagonally outward vertex normals; all
planar normals are +Z. These cases establish agreement for those represented
normals, signs and shapes. They do not establish equivalence of arbitrary normal
weighting, the kernel's `area_weighted` mode or Blender's even-offset option.
The baseline invokes Blender's native transform; it does not substitute Python
normal-offset calculations for that transform.

The spin cases operate on one attached edge of a source quad, retain the source
face and disable native merging. Native BMesh propagates source material, smooth
shading and constant colors. Its side UV fields repeat source endpoint values;
the kernel creates independent unit UV0/UV1 charts. Exactly 4, 4 and 16 generated
faces respectively differ in both UV channels. Kernel seams differ on exactly
12, 12 and 48 generated edges. The original root edge retains its authored
unmarked seam in both systems, and an unexpected root seam or a missing generated
seam fails comparison. Stored kernel quad diagonals and native tessellation are
reported separately, as for the other planar quad fixtures.

The spin geometry has unit radius and source edge length 2. For `N` segments and
signed angle `θ`, its independent total area is
`4 + 4N |sin(θ/(2N))|`, and its algebraic signed volume is
`(2/3)(N sin(θ/N) − 2 sin(θ))`. Axial travel shears each planar side parallelogram
along X without changing these values. The full-turn screw retains distinct root
and terminal coordinates; the comparison makes no zero-travel seam-closure claim.

`circularize_loop` and `space_loop` appear under the fixture file's
`unsupported_native_comparisons` with status `not_compared`. No matching native
comparator for their explicit frame/radius/spacing and ordered arclength contracts
is implemented here. They do not add passing native cases, and a Python
reimplementation is not counted as independent Blender evidence. Focused Rust
coverage remains separate.

The fixed-triangulation fixture supplies a native `quad_method` corresponding to
the kernel's stored diagonal. Native source quads themselves do not carry that
kernel metadata; the report can therefore show a different source derived
triangulation before the native operation applies the requested fixed method.
The resulting oriented triangles and their corner samples must match exactly.

Native `join_triangles` runs only on the explicit two-face pair; the fixture does
not ask Blender's matching heuristic to choose among several triangles. The kernel
retains the original shared diagonal as explicit quad metadata, while native
BMesh quads derive tessellation separately. The comparator requires this fixture
to be planar and all sampled UV/color channels affine before accepting its
representation difference. A warped or non-affine joined result fails that
acceptance path. The report includes `derived_triangle_topology_match`, independently
of polygon/corner matching; equal polygons alone are never reported as evidence
of preserving a native warped or non-affine triangulated field.

The slide and rip baselines are transparent native construction sequences, not
invocations of Blender's interactive Vertex Slide or Rip tools. The selected fan
and moved side are supplied explicitly. Native separation performs the topological
split; native translation moves only the requested side's copies. The kernel and
native result must have the same oriented polygon graph and the same attached
corner samples. The fixture does not establish pointwise texture interpolation
parity across a different implicit quad tessellation.

Individual extrusion's added translation and scale are explicit baseline steps,
not implicit behavior of `extrude_discrete_faces`. The square's vertex median
and area centroid coincide, so its scale pivot matches the kernel. This fixture
does not establish matching pivots on arbitrary asymmetric polygons.

For inset, kernel cap UVs sample the original face field. For extrusion, cap
corner values retain their originating chart. Each generated rim/side receives
its own unit UV0 chart and, when present, the same UV1 chart. Native BMesh instead
interpolates or propagates the original UV fields. Thus both individual cases
have exactly **eight differing faces in each UV channel**; material, smooth
shading and constant colors match. Kernel seams differ on all **23** inset
rim-boundary edges and **24** extrusion side-boundary edges. These are asserted
policy differences, not waived discrepancies.

The extrusion fixture is intentionally open at `z=0`: its signed volume is an
algebraic surface measurement, equal to adding a zero-height-plane closure. It
is not a closed-solid validation claim. Other open sheet fixtures also use signed
volume as an algebraic invariant.

For each controlled kernel rejection, the report requires an expected diagnostic
and verifies that the published mesh and revision stay unchanged in both
executors. It does not claim to compare every part of native document state.

## Run and retained evidence

The retained comparison summary (`artifacts/local-mesh-modeling/blender-comparison/summary.json`, archived)
reports **11/11 classified cases passing**: six direct matches, two asserted
UV/seam policy differences and three controlled support differences. All eleven
reference/GPU source and result meshes match exactly, using **Apple M5 Pro /
Metal** for actual GPU execution. Maximum accepted Blender/kernel vertex error
is `1.1920928955078125e-7`, below the declared `2e-6` tolerance. The source and final
kernel binary SHA-256 hashes are equal; the exact hash is retained in the report.
That report remains retained as its original milestone evidence. The current
comparator has seventeen pure-Python regression tests, including separate derived
triangle reporting, rejection of warped/non-affine join claims, forced diagonal
checking, nonzero crease inheritance and preservation of the original eleven inputs.

The retained topology comparison summary (`artifacts/topology-editing/blender-comparison/summary.json`, archived)
reports **18/18 classified cases passing**: eleven direct matches, two asserted
UV/seam policy differences, one explicit-versus-derived quad representation
difference and four controlled support differences. All eighteen reference/GPU
source and result meshes match exactly on **Apple M5 Pro / Metal**. Blender is
**5.1.1, build `b70da489d7f4`**. The maximum accepted vertex error remains
`1.1920928955078125e-7`. Its frozen kernel SHA-256, equal before and after the run,
is `cc232c7c4625fd243b78646225b90a3845bc9386c48905e4963500a66a2eaaa2`.
The archive manifest (`artifacts/topology-editing/blender-comparison/protocol-archives.json`, archived)
records thirty-six compressed protocol logs, each verified to decompress exactly;
raw originals are retained in the ignored backup location named by that manifest.
The original eleven-case report and fixtures are unchanged.

The retained mesh-shaping comparison summary (`artifacts/mesh-shaping/blender-comparison/summary.json`, archived)
reports **23/23 classified native cases passing**: thirteen direct matches, five
asserted UV/seam policy differences, one explicit-versus-derived quad
representation difference and four controlled support differences. Two additional
operations are explicitly not compared and excluded from those counts. All
twenty-three reference/GPU source and result meshes match exactly on **Apple M5 Pro /
Metal**, using **Blender 5.1.1, build `b70da489d7f4`**. Maximum accepted vertex error
is `4.76837158203125e-7`; the cube and planar shrink/fatten fixtures match positions
exactly. The frozen kernel SHA-256 before and after is
`5ca6cfee7c76fd7c88342ca8726d99a30b6988feff3677a08efbf167081dbc4f`.
The archive manifest (`artifacts/mesh-shaping/blender-comparison/protocol-archives.json`, archived)
records forty-six losslessly compressed protocol logs and exact decompression
verification. The original eleven-case and eighteen-case evidence is unchanged.

Build from the workspace root using the pinned toolchain and lockfile:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/blender_compare.py
```

The default run still selects the original eleven-case fixture file for historical
reproduction and writes into a new ignored directory under `artifacts/local/`.
`--binary`, `--blender` and `--fixtures` choose explicit inputs; the custom fixture
surface remains limited to the bounded convex families described above. To choose
an explicit output location, provide a new, nonexistent directory:

```sh
python3 scripts/blender_compare.py --out artifacts/local/my-blender-comparison
```

Run the eighteen-case topology extension explicitly:

```sh
python3 scripts/blender_compare.py --fixtures artifacts/topology-editing/blender-fixtures.json
```

Run the twenty-three-case mesh-shaping extension explicitly:

```sh
python3 scripts/blender_compare.py --fixtures artifacts/mesh-shaping/blender-fixtures.json
```

For a new retained run, add `--out` with a directory that does not exist, such as
`artifacts/topology-editing/blender-comparison-attempt-2`. The original evidence
and inputs are preserved. The extension includes a lineage guard that verifies
the complete preceding fixture prefix is unchanged and records its file hash
(eleven inputs for the topology extension, eighteen for mesh shaping).

The driver refuses an existing output directory and records SHA-256 hashes of the
kernel binary, Blender binary, fixture file and both Python scripts. It checks
that the kernel binary hash remains unchanged during the run. The summary records
Blender version/build hash, executor names, actual GPU adapter, tolerances,
per-fixture classifications and independent expectations. Each fixture retains
source/result meshes and complete JSONL request/response records for reference and
GPU execution. Recorded protocol logs are losslessly compressed as `protocol.json.gz`;
`protocol-archives.json` records raw/compressed hashes and verified exact decompression.
Blender stdout/stderr and its native source/result records are
retained too. A mismatch fails the command and leaves the failed report in that
fresh directory.

The original suite covers seven local operation variants through eight accepted
fixtures and three controlled support differences. The topology extension adds
all five topology operation variants through six accepted cases (including the
explicit joined-quad representation difference) and one controlled support
difference. It does not independently compare bent/closed knife paths, neighbor
holes, arbitrary non-affine colors, general nonplanar subdivision, warped or
non-affine joined-quad interpolation, interior-tip or closed-loop ripping,
rendered shading, interactive tool behavior or arbitrary meshes against Blender.
The mesh-shaping extension does not establish general normal-mode equivalence,
area-weighted shrink/fatten or even-offset parity, circularize/spacing parity,
axis-pole spin fans or welded full-turn seam closure. Focused Rust tests cover additional kernel contracts; those tests are separate
from this Blender evidence.

The edge-frame primitives (`offset_edge_loop`, `wireframe`,
`rounded_bevel_vertices` and `spherize`) are not covered by these retained native
Blender fixtures. Their analytic geometry tests and CPU/Metal workflow checks are
separate evidence; the earlier 23 classified cases do not establish parity for them.

The later `offset_internal_edge_loop`, `resample_boundary`, `curved_bridge` and
`surface_wireframe` operations are also outside the retained native Blender
comparison fixtures. Their model/API tests and intake workflow do not establish
native Blender equivalence.

`extrude_along_curve`, `offset_edge_chain`, `custom_profile_bevel` and
`guided_quad_fill` have not been differentially compared with native Blender.
Their focused geometry, attribute, transaction and execution checks are separate
from the retained Blender fixtures and do not extend the native-match counts or
establish parity with Blender's curve extrusion, bevel or grid-fill tools.

`attached_loft`, `nonplanar_quad_fill`, `variable_shell` and `angled_profile_bevel`
also remain outside the retained native Blender comparison. Their analytic tests
and CPU/Metal acceptance do not extend the native-match counts.
