# Independent panel correspondence

`mesh_panel_check.check_panels(path, vertices, faces, *, tolerance)` compares a
triangulated world-metre OBJ to an independently authored indexed polygon cage.
The SDK calls the Rust CPU verifier in `mesh-cli`, which reuses the
[OBJ reader and topology audit](obj-check.md). Standalone SDK calls can locate
the binary through `MESH_GEOMETRY_BINARY`.

```python
from mesh_panel_check import check_panels

report = check_panels(
    "panel.obj",
    [(0, 0, 0), (2, 0, 0), (2, 1, 0), (0, 1, 0)],
    [[0, 1, 2, 3]],
    tolerance=1e-6,
)
assert report["ok"], report
```

Coordinates and tolerance are in metres. Faces contain distinct zero-based cage
indices in their intended orientation. Every cage vertex must participate in a
face. Author the expectation independently; deriving it from the exported mesh
would remove the independent geometric check. Malformed cages/settings raise
`ValueError`; malformed OBJ raises `ObjCheckError`; incompatible geometry returns
`ok=False`. Early failures contain a compact issue code; complete checks also
include `counts` and the nested `obj` topology report.

The check requires a bijection between **all** OBJ position records and cage
corners. Each exported position must have exactly one cage corner within the
explicit Euclidean tolerance, and each cage corner must match exactly once.
Extra, missing, duplicated and ambiguous records fail, including unused records.
UV/normal suffixes are parsed but their values are not compared. Coordinate
values are never rounded or welded. Different vertex ordering is accepted.

Each exported triangle must belong to exactly one cage face by its three mapped
corner indices. Coplanar adjacent faces are supported, but overlapping face
vertex domains that make triangle assignment ambiguous fail. For each face,
authored and represented polygons must be simple and nondegenerate. Collinear
consecutive corners are deliberately rejected. Polygon distance from its computed
plane must be at most `tolerance`; this is a floating-point plane-distance test,
not exact mathematical coplanarity. With zero tolerance some oblique planes can
be conservatively rejected due to floating-point plane calculation.

The checker projects onto the authored face's dominant coordinate plane and
uses exact rational predicates on the supplied binary floating-point values.
Every triangle must have strictly positive area in the intended orientation in
both authored and represented projections. It then requires exactly `n-2`
triangles, each directed boundary edge once, and every internal edge exactly
once in each direction. For a simple polygon these positive oriented triangles
and boundary cancellation certify one-fold projected coverage: gaps, overlapping
fans, reversed triangles and folded fans fail without fixing the triangulation's
diagonals. This handles concave polygons as well as convex ones. The separate
OBJ audit must also pass its manifold, degeneracy and duplicate checks.

The guarantee is correspondence to the cage, bounded corner displacement, and
per-panel projected coverage/orientation. Allowed small nonplanarity is bounded
by the supplied plane tolerance; it is not analytic surface equality. This is
not a global self-intersection test between different panels, a solid-volume
proof, a collision test or a material/normal/UV audit. The cage itself may describe
an open surface or a concave solid. Global interpenetration already present in
the cage is outside this check's scope.

Budgets are fixed: 3–256 cage vertices, 1–256 faces, 3–64 corners per face,
1024 total face corners and 2048 exported triangles. Coordinates and tolerance
must be finite with magnitude at most `1e30` (tolerance must be nonnegative).
OBJ parsing retains its own byte/record limits before the smaller checker bounds
are applied. Matching and face assignment use bounded exhaustive scans; polygon
simplicity uses bounded pairwise edge tests. Exact rational predicates are used
only within these small limits. No optional unbounded mode is provided.

Focused CPU-only checks: `python3 scripts/test_mesh_panel_check.py`.

### Gate a delivery

Pass `export_checks` to `build` or `revise` to check the staged OBJ before either
deliverable is published. From the CLI pass the same object as JSON with
`--export-checks FILE`. Files are limited to 64 KiB. The two optional entries
are `panels` and `landmarks`. A verified build checks the second-process OBJ.

* `"panels": {"tolerance": tol}` checks the export against actual native face
  loops using the delivery's model-unit-to-metre scale. This verifies the
  exporter reproduced the modeled panels. Add independent design checks to
  validate the model itself.
* `"panels": {"vertices": xyz_metres, "faces": loops, "tolerance": tol}`
  checks against a separate caller-authored cage.
* `"landmarks": {"points": xyz_metres, "tolerance": tol, "cover_all": true}`
  enforces [corner correspondence](obj-check.md). Omit `cover_all` to allow
  other vertices.

A failed expectation stops publication and preserves existing files. Explicit
panel checks accept simple face loops within the documented limits; native
faces with holes require separate geometry checks.

### Caller-authored simple prisms

`mesh.simple_prism_checks(outline, height, *, plane="xy", origin=(0, 0, 0),
tolerance=...)` returns the existing `{"panels": ...}` delivery specification.
Use it for an independently authored constant-depth simple polygon target,
including concave outlines, instead of assembling two cap rows and side faces:

```python
from mesh import build, extrude, Plane, simple_prism_checks

outline = [(0, 0), (2, 0), (1, 1), (2, 2), (0, 2)]
checks = simple_prism_checks(outline, .25, plane="xz", tolerance=1e-6)
report = build(extrude(outline, .25, plane=Plane.xz()),
               binary="target/release/mesh-cli", out="artifacts/local/my-prism",
               reference=True, export_checks=checks)
```

Outline pairs are local `(u, v)` coordinates; origin is world XYZ. The frames
match [extrude's principal planes](solids.md): XY uses +X/+Y with depth along +Z,
XZ uses +X/+Z with depth along **-Y**, and YZ uses +Y/+Z with depth along +X.
Height is strictly positive. Both outline windings produce outward-oriented
caps and walls. Coordinates are copied without rounding or welding; only index
order changes. There is no repeated closing point. Collinear corners, touching
or crossing boundaries, holes and custom frames are unsupported.

All target coordinates, height and tolerance are **metres**, independently of
the model-unit scale passed to `build` or `revise`. The example models directly
in metres. For a millimetre model, author the target separately in metres and
pass `metres_per_model_unit=.001` to delivery. Parameters must be resolved by
the caller; the helper never reads the model or exported mesh. Reusing a source
outline checks exporter correspondence to that authored target, not whether the
outline satisfies an independently specified design.

The helper accepts 3–64 corners and yields 2n vertices, n+2 faces and 6n face
corners, within the existing checker limits. It validates simplicity with exact
rational predicates, finite numeric settings with magnitude at most `1e30`, and
the placed cage with the same plane/degeneracy guards. Placement that collapses
corners or depth at a large origin rejects. It adds no volume or global
self-intersection audit; delivery runs the existing panel check unchanged.
For a direct OBJ check, use `check_panels(path, **checks["panels"])`.
