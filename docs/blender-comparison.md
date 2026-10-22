# Native Blender comparison for local modeling

The local modeling comparison suite runs real native BMesh operators in a separate
headless Blender process, then runs the same fixture inputs through the kernel's
explicit reference executor and actual GPU executor. It compares represented
geometry, oriented polygon topology and selected face/corner/edge fields without
using persistent IDs. Optimization is paused; this suite makes no timing,
performance, portability or agent-success claim.

The retained [fixture definitions](../artifacts/local-mesh-modeling/blender-fixtures.json)
cover eleven small cases. The [driver](../scripts/blender_compare.py) uses the public
JSONL protocol; the [worker](../scripts/blender_compare_worker.py) imports `bmesh`
inside Blender. Blender is a verification dependency only. It is not a dependency
of the Rust kernel or document runtime.

## Baseline and method

The recorded run uses **Blender 5.1.1, build `b70da489d7f4`**, with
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
unless the discontinuity fixture supplies independent charts. The worker authors
the same BMesh fields. Its discontinuous shared edge receives the same seam as
the kernel's chart setup. Initial meshes must match geometry, oriented topology,
corner fields and edge policies before the edit is assessed.

For each accepted case, the driver requires:

- A bijection of vertices within absolute L-infinity coordinate error `2e-6`,
  followed by identical undirected edges and oriented polygon corner cycles.
  Persistent IDs, polygon starting corners and entity iteration order are ignored.
- Independent expected counts, area, algebraic signed volume, boundary edges
  and Euler characteristic; recorded bounds and no loose or over-incident edges. Area and
  signed-volume comparisons allow absolute error `2e-5`.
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
source has an explicit kernel diagonal; its native result's own Blender
triangulation is reported, while kernel subdivision rejects the input.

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
The comparator's eight pure-Python failure regression tests also pass.

Build from the workspace root using the pinned toolchain and lockfile:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/blender_compare.py
```

The default run writes into a new ignored directory under `artifacts/local/`.
`--binary`, `--blender` and `--fixtures` choose explicit inputs; the custom fixture
surface remains limited to the bounded convex families described above. To choose
an explicit output location, provide a new, nonexistent directory:

```sh
python3 scripts/blender_compare.py --out artifacts/local/my-blender-comparison
```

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

The suite covers all seven new local operation variants through eight accepted
fixtures and three controlled support differences. It does not independently
compare bent/closed knife paths, neighbor holes, arbitrary non-affine colors,
crease inheritance with nonzero source creases, general nonplanar subdivision,
rendered shading or arbitrary meshes against Blender. Focused Rust tests cover
additional kernel contracts; those tests are separate from this Blender evidence.
