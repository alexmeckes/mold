# Edit an indexed surface

Use `doc.surface("body")` on an ordinary program to edit one top-level
`indexed_surface` step. You can name a region, move it and retrieve the same
vertices after resizing or reopening. There is no need to reconstruct the
mesh, write a positions array or look up generated vertex IDs.
For saved files, [inspect and revise a batch](edit-files.md) with
`mesh.describe_edits` and `mesh.edit_files`.

## Shortcuts for repeated edits

Use `mesh.help_surface()` or `python3 -m mesh help-surface` for offline examples.
The [editable constructors](editable.md) create ordinary programs with named
controls. Call `doc.surface().controls()` to list the current program values.
For example, `doc.set_parameters(width=3)` changes both sides of a centered
editable box together.

For a local change, select once and supply only the axes that change. Starting
from a unit box, these two transactions address the same four top vertices.

```python
doc.surface().vertices(where={"z": 1}, count=4, remember="lid").shift(z=.25).apply()
doc.surface().vertices("lid", count=4).scale(x=.8, y=.8, origin=(0, 0, 0)).apply()
```

Use `.set(z=1.5)` for absolute values, `.shift(z=.25)` for offsets, or
`.map(fn)` for a per-point function. Each returns the plan for further
edits, `.prepare()` or `.apply()`. A failed operation adds neither a new
group nor partial coordinate writes. The optional name persists on commit.
Scale evaluates `origin + (coordinate - origin) * factor` on each requested
axis, defaults to the world origin and skips unchanged components.
Use `.points()` on the selection to read original coordinates without editing.

## Name a region and use it again

Run from the repository root with `PYTHONPATH=sdk/python` and an existing CLI.
This example creates a box with an editable height and adds a local offset to
its top. Both edits preserve the height control.

```python
import os
from pathlib import Path
import tempfile
from mesh import Parameter, Program, ProgramDocument, revise_surface, ring_solid
from mesh_kernel import Client

binary = os.environ.get("MESH_CLI", "target/release/mesh-cli")
local = Path("artifacts/local")
local.mkdir(parents=True, exist_ok=True)
work = Path(tempfile.mkdtemp(dir=local)).resolve()
height = Parameter("height", 1, .5, 2)
rows = [[(0, 0, z), (1, 0, z), (1, 1, z), (0, 1, z)] for z in (0, height)]
body = ring_solid(rows, side_triangles=False)
with Client(binary, reference=True) as client:
    doc = ProgramDocument(client)
    doc.build(Program().add("body", body))
    s = doc.surface()
    print(s.summary(), s.levels("z"))
    s.remember("rim", face_group="end_cap", count=4)
    s.move("rim", count=4, delta={"z": .25})
    with s.prepare() as preview:
        # A preview difference needs a role that exists on both sides.
        region = preview.inspect(s.target("row_1", count=4))["region"]
        assert region["bounds"]["max"][2] == 1.25
        preview.commit()
    doc.save(work / "box.json")

report = revise_surface(work / "box.json", work / "taller.json",
                        parameters={"height": 1.5}, binary=binary, reference=True)
with Client(binary, reference=True) as client:
    doc = ProgramDocument(client)
    doc.load(work / "taller.json")
    s = doc.surface()
    assert {p[2] for p in s.points("rim", count=4)} == {1.75}
    s.move("rim", count=4, to={"z": 2}).apply()
    assert client.resolve_target(s.target("rim", count=4))["candidate_count"] == 4
```

For a file-to-file local edit, pass a callback in place of `parameters`.
Use a fresh destination for each revision.

```python
report = revise_surface(
    work / "taller.json", work / "offset.json", binary=binary, reference=True,
    edit=lambda s: s.move("rim", count=4, delta={"x": .125}),
)
assert report["surface"]["changed_vertex_count"] == 4
```

## Select and change vertices

- `summary()` lists face and vertex group sizes, pending groups and changed
  vertex and coordinate counts. `levels("z")` returns the most common exact
  source values with ready-to-use `where` and `count` fields. The default limit
  is 32 distinct levels per axis. Use `limit=1..256` and check `truncated`.
- `points`, `remember`, `move` and `update` require an exact vertex `count`
  and at least one filter. Combine `group`, `face_group` (unique corners of
  its faces), `where={"z": 0}` and inclusive ranges such as
  `between={"x": [-1, 1]}` by intersection. All filters and
  callbacks read the original resolved f64 coordinates in the authored step,
  before downstream operations. `points` returns triples in source order.
- `remember` adds a native vertex group. The frozen membership survives
  parameter changes and later edits. The predicate is evaluated once. The new
  name is immediately available to the plan, then published as
  `body.vertices.group_rim` on commit. `target` builds a count-checked output
  reference. Resolve it again against the current document after edits.
- `move` sets `to` or adds `delta` on one or more axes. Every requested
  coordinate must change in the represented mesh. For per-point changes use
  `s.update("rim", count=4, fn=lambda p: (p[0] * 1.2, p[1], p[2]))`.
  This skips unchanged components and requires at least one change. No two
  edits can write the same coordinate. Affine coordinates keep their original
  parameter and slope. Only an exactly representable local offset can change.
- `apply(goals=...)` and `prepare(goals=...)` regenerate the full retained
  program in one native transaction. Finish planning before making another
  client request. Any intervening request invalidates the plan, even a read.
  Open a fresh surface for the next transaction. A preview context discards
  an uncommitted candidate. Use [visual review](visual-review.md) to inspect it.

## Command line

Use `python3 -m mesh inspect --source box.json --surface body --reference` to
discover names, counts and coordinate levels. For the original unit box,
save the following JSON as `edits.json` before running the command below.

```json
[
  {"op":"remember","name":"lip","where":{"z":1},"count":4},
  {"op":"move","group":"lip","count":4,"delta":{"z":0.25}}
]
```

```sh
python3 -m mesh edit-surface --source box.json --destination raised.json \
  --step body --edits edits.json --reference
```

The CLI accepts 1–64 ordered operations in a JSON file up to 64 KiB.
Only `remember` and `move` are available in this file. Use Python for callbacks.
Both paths default to GPU. These examples choose CPU explicitly.

## Scope and verification

`revise_surface` accepts exactly one of `edit` or `parameters`. Existing
controls affect every step that shares them. File edits stage full native
history, reopen it independently, compare the intended retained program,
identity, revision, executor and triangulated OBJ bytes, then publish only the
new native file without replacing any destination. The temporary OBJ is
discarded. The checks establish reproducibility. Supply native goals or
independent physical checks for design requirements.

Baked documents, precise sessions and attached dimension targets are outside
this route. Use [dimension edits](dimension-policy.md) for retained physical
targets. The native [indexed limits](indexed.md) and 1 MiB request limit
still apply. See the [20 public revision cases](../../benchmarks/agent-modeling/astra-20/regression/replay_surface.py)
for outlines, lofts, sleeves, terrain and recesses.
