# Editable profile solids in Python

For a concentric bore, reuse the center controls of the outer circle.
For example, `outer = Circle(2, center=(Parameter("offset", 1, -4, 4), 0))`
and `Sketch(outer, holes={"bore": outer.concentric(1)})` retain a single
editable X offset for both loops. The bore inherits the segment count unless
you pass a separate `segments` value.

[`mesh_profile.py`](mesh_profile.py) wraps the standard-library
[`Client`](mesh_kernel.py) with an ordinary editable construction program. Run from
the workspace root with `PYTHONPATH=sdk/python`; use an existing `mesh-cli` binary.
GPU execution remains the Client default. This example explicitly selects the CPU
reference executor and creates a fresh ignored output directory.

```python
from pathlib import Path
import tempfile
from mesh_kernel import Client
from mesh_profile import Circle, Parameter, Polygon, ProfileDocument, Rectangle, Sketch

out = Path(tempfile.mkdtemp(prefix="profile-", dir="artifacts/local")).resolve()
# All lengths below are metres.
sketch = Sketch(
    outer=[(0, 0), (.1, 0), (.1, .08), (.06, .08), (.06, .1), (0, .1)],
    holes={
        "round": Circle(radius=.006, center=(.02, .02), segments=16),
        "slot": Rectangle(size=(.015, .01), center=(.07, .03)),
        "triangle": Polygon([(.02, .06), (.03, .06), (.025, .07)]),
    },
)
with Client("target/release/mesh-cli", reference=True) as client:
    doc = ProfileDocument(client)
    doc.build(sketch, thickness=Parameter("thickness", value=.005, min=.003, max=.01))
    doc.save(out / "editable.native.json")

# Reopen the native document itself: no Python reconstruction or sidecar needed.
with Client("target/release/mesh-cli", reference=True) as client:
    doc = ProfileDocument(client)
    doc.load(out / "editable.native.json")
    doc.set_parameters(thickness=.008)
    assert doc.inspect()["program"]["parameters"]["thickness"]["value"] == .008
    doc.save(out / "edited.native.json")
    doc.export_obj(out / "solid.obj")
    doc.export_glb(out / "solid.glb")
print(out)
```

`Sketch.outer` and each named hole accept point sequences, `Polygon`, `Rectangle`,
`Circle`, `RoundedRectangle`, `Slot`, `RegularPolygon`, `Superellipse`, or a native
typed shape mapping. For example, `Superellipse(width=1.625, height=1.15625,
exponent=Parameter("exponent", 2, 2, 8), segments=32)` creates an editable
[bezel outline](../../docs/modeling-primitives.md#superellipse-sensor-bezels).
`Parameter` can also appear in shape
coordinates, sizes and radii; repeated names must have identical declarations.
`Sketch.program(thickness)` returns the native program for inspection or use with
`Client.prepare`. A literal positive thickness works too. The generated steps are
`sketch` and `solid`; targets use the count-checked `sketch.faces` output, and
extrusion retains `solid.top`, `solid.bottom`, `solid.outer_walls` and
`solid.hole_walls.<name>` roles. Resolve references again after regeneration.

`build` requires an empty ordinary document without an active program. `load`
explicitly replaces the ordinary document with a revision guard. All mutating
methods return the backend result and preserve Client timeout/recovery semantics:
if a request times out, call `client.recover()` to receive its original response.
Do not retry a mutation. Native `save` preserves the editable program and history;
it may reject at native history limits. Use Client's explicit `save_current` when
you intend to retire history in the saved copy. Export directories must exist.

The kernel remains authoritative for parameter bounds, finite values, checked f64
to f32 conversion, topology and resource limits. Ordinary profiles are XY at z=0,
with normalized winding and extrusion along +Z. Holes must be strictly contained,
disjoint and non-touching; circles are inscribed sampled polygons, not analytic
curves. There are 3–64 corners per boundary and at most 16 holes. See the
[profile contract](../../docs/profiles-and-holes.md) and
[program contract](../../docs/parameterized-modeling.md).

`export_obj` requests actual kernel triangles and metre coordinates. For
millimetre-authored geometry, pass `metres_per_model_unit=.001`. `export_glb`
uses the real GLB command and accepts its native `options` mapping; it has no unit
conversion option, so author coordinates in metres for GLB. Interchange exports
retain geometry; native files retain named holes and parameter editability.

For a literal regular or elliptical polygon shared with drawing outlines, use
`from mesh import polygon_loop`. For example,
`Polygon(polygon_loop((.15, .08), segments=16))` is an inscribed elliptical
polygon. Equal X/Y radii produce a regular polygon. The helper returns ordinary
JSON-compatible XY lists, with no repeated closing vertex; it introduces no
native shape or retained recipe. Use existing `Circle` or `RegularPolygon`
shapes when their native dimension parameters are needed.

`polygon_loop(radii, *, center=(0, 0), segments=32, clockwise=False,
rotation_degrees=0)` requires two positive literal radii, two finite literal
center coordinates in ordered pairs and 3–64 segments. Mappings, sets and
collapsed Python vertices reject; native f32 collapse checks still apply.
Rotation turns the entire ellipse counterclockwise about its center, in degrees; it does not merely shift the
sampling phase. Vertex zero is the rotated local +X endpoint. Clockwise winding
reverses the remaining vertices while preserving vertex zero. Trigonometric
results are retained without tolerance snapping or coordinate rounding. Native
precision, simplicity and resource checks still apply when building the result.
