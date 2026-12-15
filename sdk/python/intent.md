# Editable boxes and housings

Use [mesh_intent.py](mesh_intent.py) to build a solid or an open-bottom housing
with a flat roof. Dimensions are in one consistent model unit. The example uses
millimetres, positive Z up, the footprint centered on XY and the base flush with
Z zero. It requires an existing CLI and a fresh ordinary session.

Run from the workspace root with `PYTHONPATH=sdk/python`. Set `MESH_CLI` to
override the default executable. This example explicitly selects CPU reference
execution. The [Client](transport.md) defaults to GPU.

```python
import os
from pathlib import Path
import tempfile
from mesh_intent import model
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument

binary = os.environ.get("MESH_CLI", "target/release/mesh-cli")
case = (model.box(120, 80, 40).shell(3).fillet_vertical(8)
        .top.hole_grid(rows=2, columns=3, margin=12, diameter=6))

local = Path("artifacts/local")
local.mkdir(parents=True, exist_ok=True)
path = Path(tempfile.mkdtemp(dir=local)).resolve() / "case.native.json"
with Client(binary, reference=True) as client:
    # Validation discards its private candidate. Commit the preview you inspect.
    assert case.validate(client)["goals"]["passed"]
    with case.prepare(client) as candidate:
        assert candidate.inspect()["goals"]["results"][0]["measured"] == [224, 336, 115, 1, 1]
        candidate.commit()
    ProgramDocument(client).save(path)

with Client(binary, reference=True) as client:
    ProgramDocument(client).load(path)
    case.edit(client, width=144, depth=96, height=44, thickness=4,
              radius=10, diameter=8, margin=16)
    current = client.resolve_target(case.target("hole_1_1"))
    assert current["candidate_count"] == 12
    try:
        case.edit(client, margin=58)  # Would reverse the two rows.
    except KernelError:
        assert client.identity()["revision"] == current["revision"]
    else:
        raise AssertionError("Reversed rows must reject")
    with case.prepare(client, width=152) as candidate:
        candidate.commit()
print(path)
```

The file contains the original 120 × 80 × 40 program and its history. Reopening
and editing in memory leaves that file unchanged. Save a second native file if
you want the revision too. The [reference tests](../../scripts/test_mesh_intent.py)
inspect the resized outer and inner caps at Z 44 and 40, the open rim at Z zero,
and the six hole axes at X −56, 0, 56 and Y −32, 32. Run
`python3 scripts/test_mesh_intent.py` with the same executable setting.

## Authoring and selection

- `model.box(width, depth, height)` creates an immutable description. Chain
  `.shell(thickness)` for equal roof and side thickness or leave it solid.
  `.fillet_vertical(radius, segments=4)` samples all four upright corners with
  one radius, using 1–15 segments per quarter turn. The horizontal edges stay sharp.
- Add one pattern with `.top.centered_hole(diameter)` or
  `.top.hole_grid(rows=..., columns=..., margin=..., diameter=...)`.
  Grid size is 2–8 holes in total. A one-station axis is centered. Other axes
  span equally spaced centers from the shared outer edge margin to the opposite
  margin. Rows increase with Y, columns with X. Through cuts connect the roof
  to the cavity, or both ends of a solid. Each entrance and exit shares one
  axis and diameter. Circles are inscribed polygons with `segments=12` by
  default, adjustable from 3 to 64.
- `part.targets` gives fresh count-checked targets. Use `part.target("top")`,
  `"underside"`, `"outer_walls"`, housing-only `"rim"` and `"inner_walls"`, or
  `"hole_ROW_COLUMN"` for a bore's walls with one-based indices. Resolve anew
  after every publication. Generated IDs are revision-scoped.
- `part.program()` returns the ordinary [construction program](programs.md).
  `part.apply(client)` builds immediately. `part.prepare(client)` and
  `part.validate(client)` build privately. With named length changes those two
  methods preview an edit to the live program. `part.edit(client, **changes)`
  regenerates and publishes in one transaction. Use the matching part and
  session. Descriptions retain the original inputs and hold no live identity.
  On timeout call `client.recover()` for the pending response. Never replay a
  mutation to find out whether it succeeded.

## Native constraints

The grid starts with a temporary [extruded profile](../../docs/profiles-and-holes.md).
Only its bore walls survive. Separate native Scalar transforms place the walls
inward by the margin. The outer body uses a rectangle or rounded rectangle and
[solid or hollow extrusion](../../docs/modeling-primitives.md). Two
[boundary caps](../../docs/cap-boundary-region.md) join the existing bore rims
to the body. Each off-center rim must remain in its authored half-planes.
A rigid half-turn places the shell's opening at the base. Native topology goals
require the expected vertex, edge and face counts and one closed component
even for the open-bottom housing, whose material encloses a volume.

The wall offset follows the sampled side planes. There is no analytic radius
or general constraint solver. Controls are positive lengths. Native ordinary
precision, containment, contact, resource and topology checks apply at every
intermediate step. A short side, collapsed inner corner, intersecting bores,
excessive segment count or loss of representable precision may reject. No
automatic resizing, repair or fallback happens. Counts and sampling are fixed
in the definition. Use [ordinary program replacement](../../docs/parameterized-modeling.md)
for structural changes. This helper has no precise-session interface.
