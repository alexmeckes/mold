# Mirror and weld an open half

Use `mirror_weld` to finish a symmetric part from a single modeled half. It reflects a complete face component across an axis-aligned plane. The two sides share the original seam vertices and edges.

The supplied seam must contain the component’s entire boundary, a single cycle of 3–64 edges. Its vertices must lie exactly on the plane. Every other selected vertex must lie strictly on the declared side. Each selected face must be a simple polygon with 3–64 corners. A partial component, extra boundary, branched seam or invalid vertex fan rejects the edit.

| Interface | Source component | Seam |
| --- | --- | --- |
| Direct operation | `parameters.faces`, revision-scoped face IDs | `parameters.seam`, revision-scoped edge IDs |
| Named selection edit | Named face selection | `seam`, a named edge selection |
| Program edit | Count-checked face target | `seam`, a separate count-checked edge target |

Use `describe_operation` with `mirror_weld` for the typed envelopes. Supply `axis` (`x`, `y` or `z`), finite f64 `offset`, and retained `side` (`positive` or `negative`) in `params`. Program parameters evaluate in f64. Pass the exact authored offset. Positive and negative zero identify the same plane, and original source position bits survive publication.

The copy reverses face winding and the matching corner order, preserves the physical diagonal of explicit quads, and carries UV0, UV1, vertex colors at corners, material, shading, edge seam flags and crease values. Authored and represented geometry undergo local precision, orientation, closed-manifold and contact checks. Rounding error is bounded by `2e-6` relative to local feature size and motion. The coordinate-conditioning factor is `1e8`. The input mesh limit is 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 derived triangles. The result may contain twice each of these counts.

Use the face roles `original`, `mirrored` and `faces`, the vertex roles `seam` and `created`, or the edge roles `seam` and `mirrored` for later edits. Resolve them at the current revision. Ordinary documents and embedded ordinary asset parts retain the `mirror_weld_v1` capability when their content or history uses this operation.

## Editable chamfered housing

The example builds a six-face half-housing with a 0.125 × 0.125 roof chamfer. It selects `half.faces` with a count of six and `boundary_edges(half.faces)` with a count of four. Set `plane_offset` to position the source seam and mirror plane together. The parameter `reach` sets the absolute right-wall X coordinate. The completed X interval runs from `2*plane_offset-reach` to `reach`. [Editable source program](examples/mirror-weld/program.json)

The finished housing has 16 vertices, 26 edges and 12 faces. Its expected volume is `2*(reach-plane_offset)-0.015625` model units cubed. Moving the plane from 0 to 0.125 and the right wall from 1 to 1.25 increases that volume from 1.984375 to 2.234375.

Run the example and the CPU/Metal workflow from the workspace root. Give the workflow driver a fresh output directory. [JSONL example](examples/mirror-weld/example.jsonl)

```sh
target/release/mesh-cli run --reference < docs/examples/mirror-weld/example.jsonl
python3 scripts/review_mirror_weld.py --mode both \
  --binary target/release/mesh-cli --out artifacts/local/new-mirror-housing
```

The workflow checks volume, seam identity, corner fields, preview, replay, undo, redo, native reopening and rejection of a one-ULP plane mismatch. Pass `--old-reader` with an older executable to exercise native compatibility. To reproduce the existing disjoint-copy mirror’s contact rejection, run the five-face half-box fixture and compare the mesh before and after the rejected request. [Legacy mirror fixture](examples/mirror-weld/legacy-contact.jsonl)
