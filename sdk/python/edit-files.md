# Inspect and revise native parts

`mesh.describe_edits` reads editable indexed parts. `mesh.edit_files` writes one
verified native revision per selected part. Both use the ordinary Rust executor.
Use full model units and exact source coordinates.

## Find the controls first

To inspect an existing folder, run
`python3 -m mesh edit-info --source parts --detail compact --limit 256 --binary ./mesh-cli --reference`.
For an installed workspace build, substitute `target/release/mesh-cli`.
The same view is available in Python with `mesh` on your import path.

```python
import os, mesh
opts = dict(binary=os.environ.get("MESH_CLI", "./mesh-cli"), reference=True)
info = mesh.describe_edits("parts", detail="compact", limit=256, **opts)
for key, part in info.items():
    print(key, part["step"], part["truncated"])
    for name, control in part["controls"].items():
        print(name, control)
    if "levels" in part:
        print(part["levels"], part["selectors"])
```

For example, `{"value":0.39,"count":2,"axes":{"x":2},"at":{"x":0.39,"y":-0.09}}`
identifies a control that affects two vertices at one XY point. Two outline
controls can share X but have different Y coordinates. Edit both to move
the entire edge. A missing count means no displayed vertex binding.
Check `truncated` before interpreting absent entries. When no binding in
view affects vertices, the report includes groups, coordinate levels and
selectors. Omit `detail` for full selection data on every part.
Pass `expected=info` to `mesh.edit_files` to guard either view.
The destination can be new or an existing directory. Each target filename
must be unused.

## Two edits with a saved group

Run from the workspace root with `PYTHONPATH=sdk/python` and `MESH_CLI` set to
an existing executable. Use `PYTHONPATH=sdk` for a standalone SDK in `sdk/`.
The example explicitly requests the CPU reference executor. GPU is the default.

```python
import os
from pathlib import Path
import tempfile
import mesh

opts = dict(binary=os.environ["MESH_CLI"], reference=True)
local = Path("artifacts/local")
local.mkdir(parents=True, exist_ok=True)
work = Path(tempfile.mkdtemp(dir=local)).resolve()
parts = work / "parts"
parts.mkdir()
for name, height in [("stand", 2), ("trim", 1)]:
    with mesh.Client(**opts) as client:
        doc = mesh.ProgramDocument(client)
        doc.build(mesh.editable_box(2, 1, height))
        doc.save(parts / (name + ".native.json"))

info = mesh.describe_edits(parts, **opts)
assert info["stand"]["parameters"]["width"] == 2
assert info["stand"]["step_bindings"]["width"]["axes"] == {"x": 8}
edits = {
    "stand": {"width": 3.0},
    "trim": [{"where": {"z": 1}, "count": 4, "remember": "lip", "delta": {"z": .15}}],
}
report = mesh.edit_files(parts, work / "revised", edits, expected=info, **opts)
assert report["stand"]["verification"]["reproducible_export_bytes"]
mesh.edit_files(work / "revised", work / "final", {
    "trim": [{"group": "lip", "count": 4, "to": {"z": 1.3}}],
}, **opts)
final = mesh.describe_edits(work / "final", **opts)
assert final["trim"]["bounds"]["max"][2] == 1.3
assert final["trim"]["revision"] == info["trim"]["revision"] + 2
```

The output contains just the selected files. Each keeps its original name.
For an already loaded document, `mesh.edit_info(doc.inspect())` returns
the corresponding step description without file metadata.

## Choosing the right edit

- Use a **control map** such as `{"height": 2, "radius1": .4}` to change shared
  dimensions. Every step using that control regenerates. Inspect
  `parameters` for all program controls. `step_bindings` describes only direct
  nonzero affine references in the selected step, including changed axes,
  the number of distinct bound vertices and their common coordinates in
  `at`. These are source dependencies. Downstream geometry can change too.
- Use a **list of moves** for a local offset. Select with `group`, `face_group`,
  `where` (exact coordinates) or `between` (inclusive intervals). Combine
  filters by intersection. Supply an exact vertex `count` and one of `to` or
  `delta` per move. For example,
  `[{"group":"top","between":{"x":[0,1]},"where":{"y":2},"count":2,"to":{"z":0.5}}]`
  uses a named group and two constraints.
  A failed count check never widens a selector. If there are too many
  matches, the error includes a small sample of axis values and counts.
- A move can include `"remember":"ridge"` to save the membership as a
  vertex group. Reuse the group in the same plan or a later revision.
  Each selection reads the original f64 domain. Duplicate coordinate
  writes, no-op moves and loss of represented precision are rejected.
- Python also accepts a **planning callback** instead of a list, for example
  `{"trim": lambda s: s.vertices("lip", count=4).scale(x=.9, y=.9)}`.
  The helper handles submission. Callbacks should only plan changes on
  their supplied surface. See [surface edits](surface-edit.md) for private
  previews, native goals and individual controls.

## Command line

Run these from a folder containing the example's `parts/` and a fresh output
name. Save the following object in `changes.json`.

```json
{
  "stand": {"width": 3.0},
  "trim": [{"where": {"z": 1}, "count": 4, "remember": "lip", "delta": {"z": 0.15}}]
}
```

```sh
python3 -m mesh edit-info --source parts --binary "$MESH_CLI" --reference \
  --save-guards guards.json > info.json
python3 -m mesh edit-files --source parts --out revised --changes changes.json \
  --expect guards.json --binary "$MESH_CLI" --reference
```

Both commands accept `--step NAME`. If a file has exactly one top-level
`indexed_surface`, the step is inferred. Otherwise choose one explicitly.
The information command defaults to eight bindings, levels per axis and
group intersections per binding. Set `--limit` from 1 to 256. Check
`truncated` for omitted counts. `levels` uses pairs of exact values and
vertex counts. `selectors` contains examples from this particular surface.
The CLI accepts strict JSON files of at most 64 KiB each for changes and
expectations. A small full or compact report works directly with `--expect info.json`.
For larger reports, `--save-guards` writes just the five guard fields per
part from the same inspection. Use a fresh filename. Both formats require
lossless integer handling for the revision.

## Guards and publication

A directory scan reads only immediate `*.native.json` and `*.mesh.json`
files, removing the full suffix for the key. An explicit file can have any
name. Other suffixes use the file stem. Duplicate keys are ambiguous. Inspect
or change 1–64 files per call with up to 64 moves each. Other files are left
alone. Pass the discovery result as `expected` or `--expect` to pin the
selected sources by filename, content hash, document identity, revision and
step. When omitted, sources are pinned when the batch starts. Checkpoints
must be regular files up to 64 MiB each. Pass the actual file path for a
symbolic link. Each load reads a private copy made while hashing the input.

Each output goes through [native reopen verification](surface-edit.md#scope-and-verification).
One writer loads the selected documents in order. A fresh process reopens
each saved file. The helper checks input identities and staged output hashes before linking the results
into the destination. It refuses to overwrite existing files. A failed
validation publishes nothing. A late link failure rolls back links belonging
to that attempt. Readers may see individual files during publication.
Use a fresh directory when another process consumes the results.
Saved dimension targets require the [dimension-aware workflow](dimension-policy.md).
Baked meshes and precise feature stacks use their respective APIs.
