# Native Blender comparison for local modeling

The local modeling comparison suite runs real native BMesh operators in a separate
headless Blender process, then runs the same fixture inputs through the kernel's
explicit reference executor and actual GPU executor. It compares represented
geometry, oriented polygon topology and selected face/corner/edge fields without
using persistent IDs. Optimization is paused; this suite makes no timing,
performance, portability or agent-success claim.

The original [fixture definitions](../artifacts/local-mesh-modeling/blender-fixtures.json)
cover eleven small cases. The [topology-editing extension](../artifacts/topology-editing/blender-fixtures.json)
preserves those inputs and adds seven cases for face conversion, explicit-rail
vertex slide and local fan ripping. The [driver](../scripts/blender_compare.py) uses the public
JSONL protocol; the [worker](../scripts/blender_compare_worker.py) imports `bmesh`
inside Blender. Blender is a verification dependency only. It is not a dependency
of the Rust kernel or document runtime.

## Baseline and method

Both recorded suites use **Blender 5.1.1, build `b70da489d7f4`**, with
`--background --factory-startup --disable-autoexec --threads 1`. It creates private
BMesh values and invokes their native operators. It does not connect to, modify,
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

The retained [comparison summary](../artifacts/local-mesh-modeling/blender-comparison/summary.json)
reports **11/11 classified cases passing**: six direct matches, two asserted
UV/seam policy differences and three controlled support differences. All eleven
reference/GPU source and result meshes match exactly, using **Apple M5 Pro /
Metal** for actual GPU execution. Maximum accepted Blender/kernel vertex error
is `1.1920928955078125e-7`, below the declared `2e-6` tolerance. The source and final
kernel binary SHA-256 hashes are equal; the exact hash is retained in the report.
That report remains retained as its original milestone evidence. The current
comparator has fourteen pure-Python regression tests, including separate derived
triangle reporting, rejection of warped/non-affine join claims, forced diagonal
checking, nonzero crease inheritance and preservation of the original eleven inputs.

The retained [topology comparison summary](../artifacts/topology-editing/blender-comparison/summary.json)
reports **18/18 classified cases passing**: eleven direct matches, two asserted
UV/seam policy differences, one explicit-versus-derived quad representation
difference and four controlled support differences. All eighteen reference/GPU
source and result meshes match exactly on **Apple M5 Pro / Metal**. Blender is
**5.1.1, build `b70da489d7f4`**. The maximum accepted vertex error remains
`1.1920928955078125e-7`. Its frozen kernel SHA-256, equal before and after the run,
is `cc232c7c4625fd243b78646225b90a3845bc9386c48905e4963500a66a2eaaa2`.
The [archive manifest](../artifacts/topology-editing/blender-comparison/protocol-archives.json)
records thirty-six compressed protocol logs, each verified to decompress exactly;
raw originals are retained in the ignored backup location named by that manifest.
The original eleven-case report and fixtures are unchanged.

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

For a new retained run, add `--out` with a directory that does not exist, such as
`artifacts/topology-editing/blender-comparison-attempt-2`. The original evidence
and inputs are preserved. The extension includes a lineage guard that verifies
all eleven original fixtures are unchanged and records their file hash.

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
Focused Rust tests cover additional kernel contracts; those tests are separate
from this Blender evidence.
