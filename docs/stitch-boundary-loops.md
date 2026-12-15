# Stitch two anchored boundary loops

Use `stitch_boundary_loops` to join two open mesh components and keep one rim fixed. For example, a bellows can meet the end of a duct even when there is a narrow collar behind the bellows mouth. Select both mating loops, choose one corresponding start vertex on each loop, and set the maximum distance any moving vertex may travel.

| Interface | Fixed rim | Moving rim | Start vertices in `params` |
| --- | --- | --- | --- |
| Direct operation | `primary` edge IDs | `moving` edge IDs | `primary_start` and `moving_start` vertex IDs |
| Selection edit | Main edge selection | `moving` edge selection name | Two singleton vertex selection names |
| Construction program edit | Main count-checked edge target | `moving` count-checked edge target | Two vertex targets with counts exactly one |

All three forms take `params.max_displacement`. Resolve direct IDs on the current revision and preserve their full u64 values. Request the complete typed forms with `{"command":"describe_operation","operation":"stitch_boundary_loops","detail":"full"}`.

Each rim must be a simple cycle of 3–64 boundary edges with exactly one incident source face per edge. The loops must have equal counts, share no vertices and belong to different oriented manifold face-connected components. Put each start vertex on its own rim. The kernel walks the fixed rim in the direction given by its faces and the moving rim in reverse, then pairs the walks by index. The pairing is independent of the input edge order.

The displacement bound is finite and between 0 and 1,000,000 inclusive. Scalar programs evaluate it in binary64. The kernel compares each pair’s exact squared displacement to the squared bound. Geometry checks also verify triangle orientation and conditioning, physical triangulation, manifold incidence and contact with surrounding components. Coincident disconnected input surfaces are subject to the ordinary source contact check.

## Join a bellows to a duct

The example joins two five-sided rims across a gap of 0.125. At the original dimensions the collar is 0.0625 long and the bellows scale is 1.125. Change the collar to 0.03125 and the scale to 1.1875 to edit the shape. Both poses have 30 vertices, 55 edges and 27 faces. The enclosed volume changes from 4.3865966796875 to 4.4872283935546875. Setting the motion bound to `0.12499999999999999` rejects the stitch and preserves the previous revision. [Editable program](examples/stitch-boundary-loops/program.json) · [JSONL requests](examples/stitch-boundary-loops/example.jsonl)

Run the requests from the workspace root.

```sh
target/release/mesh-cli run --reference < docs/examples/stitch-boundary-loops/example.jsonl
```

To preview and publish an edit in Python, put `sdk/python` on `PYTHONPATH`.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/stitch-boundary-loops/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="collar")
    changes = [{"command": "set_parameters", "values": {
        "collar_length": 0.03125, "bellows_scale": 1.1875
    }}]
    with client.prepare(changes, request_id="shape", detail="compact") as preview:
        preview.commit()
```

## Outcomes and limits

The stitch retires the moving rim’s vertex and edge IDs. It rewires their incident faces and surviving edges to the fixed rim. Existing face IDs, corner order, UV0, optional UV1 and colors, materials, shading, hole names and quad diagonals survive. Paired seam flags and crease values must agree bit for bit, including the sign of zero. Other vertex coordinates and the ID allocator retain their values.

The `primary` and `moving` face roles include all faces incident on their respective rims. The `faces` role is their union. Resolve `joined.vertices.seam` and `joined.edges.seam` for the surviving fixed-rim IDs in traversal order.

The input supports up to 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 physical triangles. Ordinary and asset checkpoints record `stitch_boundary_loops_v1` for retained use, including history. Topology work runs on the CPU. The two-configuration workflow also exercises device recipe execution when constructing the source.

The existing global weld considers nearby interior vertices on this collar and rejects the edit. [Recorded global-weld request](examples/stitch-boundary-loops/legacy-weld.jsonl)

Run the complete workflow with a pre-stitch binary for the old-reader checks and a fresh output directory.

```sh
python3 scripts/review_stitch_boundary_loops.py --mode both --old-reader OLD_CLI --out NEW_DIRECTORY
```
