# Named sketch-to-solid programs in Python

[`mesh_solid.py`](mesh_solid.py) builds ordinary native programs using the existing
[`mesh_program`](programs.md) and [`mesh_profile`](profiles.md) vocabulary. It adds
plane-oriented extrusion, world-Z revolution and matched-section lofts. No geometry
kernel, generated entity IDs, resampling, repair or sidecar is involved. Save one
native document, reopen it independently and change its retained parameters.

Run this complete example from the workspace root with `PYTHONPATH=sdk/python`
and an existing `target/release/mesh-cli`. All lengths below are metres. The Client
defaults to GPU execution; this example explicitly chooses CPU reference execution.

```python
from pathlib import Path
import tempfile
from mesh_kernel import Client
from mesh_solid import (Parameter, Plane, RoundedRectangle, Sketch, Slot,
                        SolidDocument, SolidProgram)

local = Path("artifacts/local")
local.mkdir(exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="solid-", dir=local)).resolve()
width = Parameter("width", .12, .10, .16)
thickness = Parameter("thickness", .006, .003, .01)
program = (SolidProgram()
    .sketch("outline", Sketch(RoundedRectangle((width, .08), .008),
                             {"opening": Slot(.04, .012)}))
    .extrude("body", "outline", thickness, plane=Plane.xz((0, 0, .04))))

with Client("target/release/mesh-cli", reference=True) as client:
    doc = SolidDocument(client)
    doc.build(program)
    doc.save(out / "source.native.json")

# The new process needs only the native file, not the original Python program.
with Client("target/release/mesh-cli", reference=True) as client:
    doc = SolidDocument(client)
    doc.load(out / "source.native.json")
    doc.set_parameters(width=.14, thickness=.008)
    assert doc.inspect()["program"]["parameters"]["width"]["value"] == .14
    doc.save(out / "edited.native.json")
    doc.export_obj(out / "solid.obj")
    doc.export_glb(out / "solid.glb")
print(out)
```

`SolidProgram` inherits `Program.add`, `edit` and `program`. `SolidDocument` is the
common `ProgramDocument`: its revision guards, mutation timeout recovery, native
save/history limits and explicit document replacement on `load` apply unchanged.
After a timeout, call `client.recover()` for the outstanding response; never retry
the mutation. `build` requires an ordinary session without an active program. An
empty ordinary document is the usual starting point. Precise sessions use their
separate API.

The small authoring vocabulary is:

| Call | Native behavior |
| --- | --- |
| `sketch(name, Sketch(outer, holes={...}))` | Earlier-only `define_profile` resource; no mesh entities |
| `extrude(name, profile_name, height, plane=Plane())` | Append resource, transform its vertices, then `extrude_profile` |
| `revolve(name, profile_name, angle_degrees=360, segments=32)` | Append radial/Z section in world XZ, then native `revolve` about +Z |
| `loft(name, sections, material=0)` | Native `loft_resources` through ordered `Section` values |

Names are native program names: ASCII letters, digits and underscores, up to 64
characters. Extrusion/revolution also reserve `NAME__profile` and `NAME__plane`, so
their caller names can be at most 55 characters. Native program name, step and
parameter budgets still apply (128 steps, 64 parameters); these consumers use three
steps each. Definitions must precede their consumers in the same scope. No implicit
solid union occurs between successive consumers; intersecting surfaces can reject.
Each intermediate action is validated: an appended XY profile can contact existing
geometry before its placement, even when the final solid would be separated.
Use local part documents for independently overlapping assembly parts.

`Parameter` and `parameter.ref(scale=..., offset=...)` retain the native typed
Scalar arithmetic in shape dimensions, coordinates, height, angle and plane origins.
No Python evaluation or coordinate rounding is applied to these references. Native
parameter bounds, f64-to-f32 checks, topology and resource validation remain
authoritative. Basis axes and segment counts are fixed literals.

Plane coordinates `(u, v)` map to `origin + u*axis_u + v*axis_v`. The default is XY
at world zero. Positive extrusion starts at that plane and follows `axis_u cross
axis_v` for a positive height in world units:

| Plane | `axis_u` | `axis_v` | Positive extrusion |
| --- | --- | --- | --- |
| `Plane()` / `Plane.xy(origin)` | +X | +Y | +Z |
| `Plane.xz(origin)` | +X | +Z | -Y |
| `Plane.yz(origin)` | +Y | +Z | +X |

For a fixed arbitrary orientation, use e.g.
`Plane(origin=(0, 0, 0), axis_u=(.6, .8, 0), axis_v=(0, 0, 1))`.
Axes must be finite literal orthonormal vectors within the existing native loft
frame bound of `1e-5`; skew, scaled and parameterized bases reject in this wrapper.
Axes are never normalized or rounded. The placement's third column is their
authored cross product. Native conversion and geometry validation can still reject
a frame or constructed surface. The actual represented profile normal determines
extrusion direction. For extrusion, `NAME.bottom` is the start plane and `NAME.top`
is the translated cap; `NAME.outer_walls`, `NAME.hole_walls.HOLE`, and the native
edge roles remain available. Use `output_target` from `mesh_program` with explicit
cardinality, and re-resolve after regeneration.

A revolution sketch uses `(radius, world_z)`, placed as `(radius, 0, world_z)`.
The axis is world +Z through `(0, 0, 0)`; positive angles rotate +X toward +Y.
For example, a hollow cylindrical section is:

```python
from mesh_solid import Polygon
turn = (SolidProgram()
    .sketch("radial", Sketch(Polygon([(.02, 0), (.03, 0), (.03, .05), (.02, .05)])))
    .revolve("body", "radial"))
```

The default full turn closes its seam without a duplicate endpoint ring. Partial
turns have `start_cap` at angle zero and `end_cap` at the positive authored angle.
`faces`, `sides` and native `surfaces.edge_i` roles also remain available. Angles
must be positive and at most 360 degrees; intervals are literal integers from 3
through 64. A source must have one boundary and lie on one radial side of the axis.
Bores use inner radial edges of this cross-section, not named sketch holes. Axis
crossing, isolated pole contact and separated pole chains reject. See the full
[revolve contract](../../docs/revolve.md).

Lofts use named sketch resources at explicit section frames. Holes are supported:

```python
from mesh_solid import Rectangle, Section
rise = Parameter("rise", .08, .06, .12)
duct = (SolidProgram()
    .sketch("base", Sketch(Rectangle((.10, .08)), {"bore": Rectangle((.06, .04))}))
    .sketch("tip", Sketch(Rectangle((.08, .06)), {"bore": Rectangle((.04, .02))}))
    .loft("body", [Section("base"), Section("tip", Plane.xy((0, 0, rise)))]))
```

Use 2–32 sections with matching ordered hole names and corresponding loop corner
counts. `Section(profile_name, plane=Plane(), seam_offsets=())` retains the native
per-loop cyclic seam offsets: empty means zero, otherwise supply one valid offset
per loop, outer first, after winding normalization. Start/end caps belong to the
first/last sections; reversed progression is supported by the native contract.
Origins must progress consistently through endpoint planes; strong folds and
surface contacts reject. `start_cap`, `end_cap`, `outer_walls`, `hole_walls.HOLE`
and `surfaces.edge_i` are native roles. These are matched sampled profiles with
piecewise planar walls, without inferred correspondence or constant wall-thickness
guarantees between sections. See the [loft contract](../../docs/solid-modeling.md#loft).

All existing profile forms work in outer loops and named holes: point sequences,
`Polygon`, `Rectangle`, `Circle`, native shape mappings, and these native wrappers:

| Shape | Meaning and fixed sampling |
| --- | --- |
| `RoundedRectangle(size, radius, center=(0, 0), segments=4)` | Full width/height; both sizes strictly greater than twice the radius; 1–15 intervals per corner; `4*(segments+1)` corners |
| `Slot(length, width, center=(0, 0), segments=8)` | Full end-to-end length along local u; `length > width > 0`; 2–31 intervals per semicircle; `2*(segments+1)` corners |
| `RegularPolygon(radius, sides=6, center=(0, 0), rotation_degrees=0)` | Circumradius, 3–64 sides, first vertex on +u at zero rotation; rotation within ±3600 degrees |

These shapes also work directly in `mesh_profile`. Curves are sampled polygons,
not analytic circles/fillets. Each loop has 3–64 corners, there are at most 16
holes and 1,024 corners per face; holes must be strictly contained, disjoint and
non-touching. Native attribute, precision, surface-contact and resource guards
remain unchanged. See [profile semantics](../../docs/profiles-and-holes.md) and
[native shapes](../../docs/modeling-primitives.md).

Run the focused checks with `python3 scripts/test_mesh_solid.py`. They use an
existing release binary with the explicit CPU reference executor, write only to
a fresh ignored `artifacts/local/solid-sdk-test-*` directory, and check independent
sampled volumes, world bounds, cap normals, native shape defaults, named hole
roles, native reopen/parameter edits and atomic rejection. They do not build Rust
or claim GPU verification.
