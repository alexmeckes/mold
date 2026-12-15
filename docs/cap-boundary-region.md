# Cap a planar housing with named ports

Use `cap_boundary_region` to add one polygon over an existing outer rim while keeping selected openings in the polygon. The outer rim and every hole must be a complete boundary loop with one incident source face per edge. All loops must lie exactly in one plane in the represented mesh. Supply up to eight vertex-disjoint, non-nested holes strictly inside the outer loop. Pass an empty list to cap a simple opening.

| Interface | Outer rim | Ordered holes |
| --- | --- | --- |
| Direct operation | `outer` contains 3–64 live edge IDs | `[{name, edges}]` |
| Selection edit | Primary edge selection | `[{name, selection}]` |
| Construction program edit | Primary count-checked edge target | `[{name, target}]`, each with its own edge-count bounds |

All three forms take `params.material`. Each rim contains 3–64 distinct edges. Give each hole a unique 1–64 byte name using ASCII letters, digits, underscores, dots or hyphens. The caller supplies the hole order. The neighboring faces determine winding, and the lowest vertex ID determines each ring’s start. The model keeps every source vertex, edge, face, and associated attribute. It adds one flat-shaded face with UV0 normalized over the outer rim’s dominant-axis projection. UV1 and corner colors are optional and unset on the new face.

Discover the typed request forms with `{"command":"describe_operation","operation":"cap_boundary_region","detail":"full"}`. The face roles are `faces` and `cap`. Edge and vertex roles are `outer`, `holes.NAME` and `rims`. Resolve names such as `lid.edges.holes.left_port` on the current revision.

## Model a two-port housing

The example builds a bottom grid and walls around two open ports. A 16-edge outer loop and two four-edge hole loops form the top face. The program intersects named wall groups with the current boundary to recover each rim after an edit. A half-width of 2 and height of 1 give an enclosed volume of 6. Changing those dimensions to 2.25 and 1.25 keeps both port sizes fixed and gives a volume of 8.75. Both poses have 48 vertices, 86 edges, 38 faces and 100 physical triangles. [Program](examples/cap-boundary-region/program.json) · [JSONL requests](examples/cap-boundary-region/example.jsonl)

Run the example from the workspace root.

```sh
target/release/mesh-cli run --reference < docs/examples/cap-boundary-region/example.jsonl
```

To preview the edit through the Python SDK, put `sdk/python` on `PYTHONPATH`.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/cap-boundary-region/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="housing")
    changes = [{"command": "set_parameters", "values": {"height": 1.25, "half_width": 2.25}}]
    with client.prepare(changes, request_id="resize", detail="compact") as preview:
        preview.commit()
```

## Limits and recovery

The source may contain up to 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 derived triangles. The result has the same triangle budget. The planner checks exact coplanarity, hole containment, UV orientation, manifold incidence and physical contacts. A single represented binary32 step out of plane rejects the edit atomically. The ordinary and asset native formats record `cap_boundary_region_v1` wherever they retain use of the operation, including history and abandoned requests.

For a comparison, the existing `fill_boundaries` edit creates a disk per loop. On this housing those disks intersect. The precise interface exposes its own `precise_cap_boundary` operation. [Recorded independent-disk request](examples/cap-boundary-region/legacy-contact.jsonl)

Run the physical workflow with a pre-cap CLI as the old reader and a fresh output directory. It exercises the two poses, direct ring-volume integration, UVs, preview and replay, ordinary and asset recovery, and CPU/Metal mesh equality.

```sh
python3 scripts/review_cap_boundary_region.py --mode both --old-reader OLD_CLI --out NEW_DIRECTORY
```
