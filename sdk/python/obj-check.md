# Audit an exported OBJ

`mesh_obj_check.py` uses the Rust checker in `mesh-cli` to audit an actual
triangulated OBJ on disk. It requires world-coordinate XYZ positions and uses the
file's represented binary64 positions and vertex indices directly. It works with
exports from the kernel and other tools. The CPU checker can run independently
of a modeling session.

Build the checker from the workspace root. Set `MESH_GEOMETRY_BINARY` to the
path to a matching executable if it is installed outside the workspace.

```sh
cargo build --locked --release -p mesh-cli
python3 sdk/python/mesh_obj_check.py artifacts/local/my-model/model.obj \
  --expected '{"counts":{"components":1},"topology":{"closed":true}}'
```

Or import it with `sdk/python` on the Python module path:

```python
from mesh_obj_check import check_obj, read_obj

report = check_obj("artifacts/local/my-model/model.obj", expected={
    "counts": {"components": 1},
    "topology": {"closed": True},
})
if not report["ok"]:
    raise RuntimeError(report)
positions, triangles = read_obj("artifacts/local/my-model/model.obj")
```

`expected` is an optional recursive subset of the report, using **exact** equality.
The checker does not infer dimensions, change targets, or introduce tolerances.
Use the reported numbers with explicitly authored physical tolerances when exact
equality is inappropriate. Unknown expectation keys raise `ValueError`; `ok` and
`expected_mismatches` cannot themselves be expected. Bounds are XYZ lists rather
than tuples. No expected fields means an open, connected or disconnected valid
surface can pass. Request `topology.closed` and `counts.components` explicitly
when the deliverable requires a single closed surface.

The compact deterministic report includes:

| Field | Meaning |
| --- | --- |
| `ok` | No listed defects and no expectation mismatches |
| `counts.vertices`, `used_vertices`, `edges`, `triangles` | Actual position-record count, referenced positions, unique unordered indexed triangle edges, and face records |
| `counts.components` | Face components connected through shared indexed edges; a shared vertex alone does not connect components |
| `counts.boundary_edges`, `boundary_loops`, `boundary_nonloop_components` | Edges incident to one triangle, boundary components whose vertices all have degree two, and other boundary components |
| `counts.nonmanifold_edges`, `nonmanifold_vertices` | Edges with more than two incident triangle uses or self edges; vertices whose triangle links are not a single cycle or boundary path |
| `counts.winding_conflicts` | Two-use edges traversed in the same direction by both triangles |
| `counts.zero_area_triangles` | Triangles with zero computed world-space area, including repeated corners |
| `counts.duplicate_triangles` | Extra copies of the same unordered indexed triangle, including reversed copies |
| `counts.geometric_duplicate_triangles` | Extra copies of the same unordered exact coordinate triple, including copies with different indices |
| `counts.orphan_vertices` | Positions unused by any triangle |
| `counts.duplicate_position_vertices` | Extra position indices sharing an exactly equal XYZ tuple; informational, without welding |
| `topology.edge_manifold`, `vertex_manifold`, `consistently_oriented` | Indexed edge/link checks and shared-edge winding consistency; orientation consistency also requires edge manifoldness |
| `topology.closed` | Nonempty edge- and vertex-manifold surface without boundary; this field alone does not assert winding or geometric quality |
| `topology.euler_characteristic` | `used_vertices - edges + triangles`; excludes orphan vertices |
| `bounds.min`, `bounds.max`, `max_abs_coordinate` | Bounds and largest absolute coordinate over all represented positions, including any reported orphans; null for no positions |
| `area.total`, `area.min`, `area.max` | Summed, smallest, and largest triangle areas in squared coordinate units; null for no triangles |
| `signed_volume` | Signed triangle volume sum in cubed coordinate units, or null when its preconditions do not hold |
| `issues` | Defect codes, total counts, and at most eight witnesses per code |
| `expected_mismatches` | Exact expected and actual values, ordered by field path |
| `self_intersections` | Always `"not_checked"` |

Issue witnesses use one-based position indices, triangle record numbers, or pairs
of position indices for edges. `read_obj` is the explicit larger-data interface:
it returns `(positions, triangles)` as lists of XYZ float tuples and zero-based
integer triples. It does not expose shading attributes because this audit checks
represented geometry and topology, independently of shading normals.

Nonmanifold edges or vertex links, winding conflicts, zero-area triangles,
duplicate triangles, unused vertices, and an empty surface produce `ok: false`.
Duplicate-coordinate counts alone do not fail: separate indices can intentionally
represent seams or separate touching parts. UV/normal suffixes on shared position
indices preserve connectivity. Separate position indices remain separate even
when XYZ coordinates are exactly equal. A seam-split closed shape may therefore
report open components. This report describes the indexed export; it cannot
establish that distance-welding would preserve the authored topology. There is no
welding option. Explicitly choose and document a separate topology interpretation
if an external workflow requires one; never silently distance-weld to clear a
failed expectation. Exactly coincident triangle copies are still reported as
geometric duplicates across distinct indices.

Volume is reported only for closed, consistently oriented, nondegenerate manifold
surfaces without geometric duplicate triangles. A separate local origin for each
face component reduces translation cancellation. Components retain their authored
orientation: reversed outer shells produce negative volume and correctly oriented
inner cavity shells subtract from the signed total. The checker does not infer
containment or enforce outward normals. Areas and diagnostic volumes use binary64
arithmetic with compensated summation on the represented mesh.

When verifying a kernel export against a native snapshot, compare the actual
`read_obj` coordinate triangles to that snapshot's physical world-coordinate
triangles, including coordinate multiplicities and winding. Use the native
snapshot's logical topology separately when its polygon edges differ from OBJ
triangulation diagonals. Equal counts alone do not establish equal geometry;
equal geometry alone does not establish equal logical connectivity. This module
does not independently open native files or claim that such a comparison occurred.

The checker does **not** detect global self-intersections, general overlaps,
containment, clearance, slivers under an authored nonzero area threshold, analytic
accuracy, or material/UV quality. Passing means the listed checks passed, not that
the surface is a valid intersection-free solid.

Parsing accepts UTF-8, comments, `v`, `vt`, `vn`, triangular `f`, and metadata
`o`, `g`, `s`, `mtllib`, `usemtl`. Face corners support `v`, `v/vt`, `v//vn`,
and `v/vt/vn`, with standard negative indices relative to the records preceding
the face. Every supplied suffix index is validated. Positive indices must also
reference preceding records. Optional homogeneous vertex weights must equal 1;
other weights require an explicit world-coordinate export first. Polygon faces,
points, lines, freeform geometry, invalid indices, unsupported records, and
nonfinite coordinates are rejected with `ObjCheckError` (a `ValueError`) naming
the file and line. Missing files also raise `ObjCheckError`.

Input limits are 32 MiB total, 16 KiB per line, 250,000 positions, 250,000
triangles, 500,000 combined texture/normal records, and absolute numeric coordinate
values at most `1e90`. These finite budgets bound parsing and derived arithmetic;
they are not kernel quality-policy limits. Rejected input is never partially
reported as a successful mesh audit. The CLI prints JSON and exits 0 for a passed
audit, 1 for defects or expectation mismatches, and 2 for parse/expectation errors.

Focused tests:

```sh
python3 scripts/test_mesh_obj_check.py
```

### Check authored corners

Use `check_landmarks` when the brief specifies actual mesh corners. Supply the
expected XYZ positions in OBJ units and your Euclidean distance tolerance:

```python
from mesh import check_landmarks

corners = check_landmarks("model.obj", [(0, 0, 0), (2, 1, 0)], tolerance=1e-5)
assert corners["ok"], corners
```

Each target must lie within tolerance of a position used by a triangle.
Set `cover_all=True` when every used position must also lie near one of your
targets. The result includes both maximum distances, the worst zero-based
target index and one-based OBJ vertex number. Extra edge subdivisions can
legitimately fail the reverse check. Use native nearest-surface probes for
points on a face interior. Landmark checks ignore multiplicity and winding.
Inputs are bounded to 4,096 targets and eight million vertex/target pairs.
