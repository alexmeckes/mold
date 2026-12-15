# Native construction programs in Python

[`mesh_program.py`](mesh_program.py) provides a small authoring surface for existing
ordinary native actions. It reuses [`Client`](mesh_kernel.py), parameter
regeneration, native history and exports. It does not evaluate geometry in Python.
Run from the workspace root with `PYTHONPATH=sdk/python` and an existing CLI binary.

```python
from pathlib import Path
import tempfile
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument, output_target

out = Path(tempfile.mkdtemp(prefix="program-", dir="artifacts/local")).resolve()
height = Parameter("height", value=.12, min=.08, max=.2)
program = (Program()
    .add("section", "profile",
         outer={"kind": "rectangle", "size": [.04, .02], "center": [0, 0]},
         holes=[])
    .edit("tube", output_target("section", "faces", "face", count=1), "sweep",
          path=[[0, 0, 0], [0, 0, height]], initial_up=[0, 1, 0], twist_degrees=0)
    .edit("finish", output_target("tube", "end_cap", "face", count=1),
          "set_material", material=3))

# All coordinates are metres. CPU reference execution is explicit.
with Client("target/release/mesh-cli", reference=True) as client:
    client.describe_operation("sweep")   # schemas.program_edit and contract
    client.describe_command("apply")     # transaction envelope
    doc = ProgramDocument(client)
    doc.build(program)
    doc.save(out / "editable.native.json")

# The native file contains the program; no Python source or sidecar is needed.
with Client("target/release/mesh-cli", reference=True) as client:
    doc = ProgramDocument(client)
    doc.load(out / "editable.native.json")
    doc.set_parameters(height=.16)
    assert doc.inspect()["program"]["parameters"]["height"]["value"] == .16
    doc.save(out / "edited.native.json")
    doc.export_obj(out / "tube.obj")
    doc.export_glb(out / "tube.glb")
print(out)
```

`Program.add(name, kind, **fields)` accepts any existing native `ProgramAction`
kind. Alternatively pass its complete typed mapping as `add(name, action)`.
`edit(name, target, operation, **fields)` builds an ordinary targeted `edit`
action; its operation can likewise be a kind string or complete mapping.
Nested bodies, resources and native target sources remain ordinary mappings.
`program.program()` returns a fresh JSON-compatible version-1 definition for
inspection or `Client.prepare`. `ProgramDocument.build` also accepts a native
program mapping and captures the current ordinary mesh as its immutable base;
it requires no active program. `ProfileDocument` retains its existing sketch
interface and shares the same document and parameter implementation.

## Combine named solids

Use a named body for Boolean union, difference or intersection. Its program
runs in isolation. Each use places a copy against the current solid. For example,
cut two through-openings that share one editable width:

```python
from mesh_program import Parameter, Program
width = Parameter("opening_width", .05, .025, .075)
cutter = Program().add("tool", "box", size=[width, .025, .2])
plate = (Program()
    .body("opening", cutter)
    .add("blank", "box", size=[.4, .2, .1])
    .boolean_body("left", "difference", "opening", offset=(-.1, 0, 0))
    .boolean_body("right", "difference", "opening", offset=(.1, 0, 0)))
```

Pass `plate` to `ProgramDocument.build`. A body's named steps can include sketch
solids and targeted edits. Declare bodies before use. The native kernel validates
closed surfaces, placement and the resulting mesh on every parameter change.
[Composable solid contracts](../../docs/composable-solids.md)

For a revolution, replace the sweep edit with the native `revolve` edit and its
`axis_origin`, `axis_direction`, `angle_degrees` and literal `segments` fields.
The axis must lie in the profile plane, and the isolated single-boundary profile
must not cross it. Discover `revolve` independently; sweep and revolve have
different geometric and output-role contracts. See
[constructors and sweep](../../docs/sweep-and-constructors.md) and
[modeling primitives](../../docs/modeling-primitives.md).

A `Parameter` in a typed Scalar field declares its name and finite bounds. Repeated
names must have identical declarations. `height.ref(scale=-1, offset=.3)` emits
the native affine reference, evaluated in authored f64 arithmetic by the kernel.
Use `Program(parameters=[height])` to declare a parameter used through raw
`{"parameter": "height"}` mappings. Count, material and other literal-only fields
do not accept Scalar references. Builders deliberately do not invent wrappers or
validate a second copy of the native schema: use `describe_operation` for each
operation's `schemas.program_action`/`schemas.program_edit`, and `schema` for the
complete typed bundle. A direct operation's `parameters` envelope differs from
an action or edit. Only existing native program actions are available; precise
sessions and feature-stack commands are separate interfaces.

`output_target(step, role, entity_kind, count=N)` requires exact cardinality.
For an explicit range, pass `min_count` and `max_count` instead. The kernel checks
that the named output still exists, has the right kind and satisfies the count on
every regeneration. No generated IDs are guessed. Resolve live references again
after each edit; Python integers preserve u64 IDs. Native limits, topology,
attributes, resource bounds and checked f64-to-f32 conversion remain authoritative.

All document methods return actual backend reports. `load` replaces the current
ordinary document with a revision guard. `save` preserves native history; explicit
`client.save_current` retires history in the saved copy when intended. Export parent
directories must exist. OBJ requests native triangles in metres (pass
`metres_per_model_unit=.001` for millimetre source coordinates); GLB uses authored
coordinates and accepts its native `options` mapping. GPU remains the Client default.
After a timeout call `client.recover()` for the original response; never retry the
mutation. See the [program contract](../../docs/parameterized-modeling.md).
