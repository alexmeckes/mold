# Core primitive composition

This guide records the earlier composition milestone. The follow-up
[seam-aware bevel and mixed surface inset](seam-bevel-mixed-inset.md) addresses its
attributed-box bevel blocker. Historical reports and fixtures below remain unchanged.

The engine has a broad set of construction and editing tools. This pass broadens
three existing contracts so their outputs remain useful as inputs to subsequent
edits. It adds no operation names and makes no performance claim. Optimization
remains paused.

| Edit | Supported continuation |
| --- | --- |
| Basic `inset` with UV1 or corner colors | Cap channels remain exact; rim samples copy boundary endpoints `[i,j,j,i]`, matching existing UV0 behavior. UV1 and colors are independently optional. |
| Basic `inset` or `extrude` on planar explicit-diagonal quads | The cap keeps its authored diagonal and corner order. This includes planar caps published by `quad_shell`. |
| `extrude_normal_region` and `extrude_curved_region` | A connected disk may contain triangles, quads or both. Triangular caps stay triangular, allowing further edits to `variable_shell` skins. |

Basic inset still requires a strictly convex planar face and rejects oversized
insets. Use `inset_region` or `inset_faces_individual` for their documented concave
contracts. Basic extrusion still rejects warped explicit quads; use the bounded
region tools. The existing planarity tolerance, precision, fold, resource and
contact guards remain unchanged.

Basic inset caps retain material, shading and corner channels. Rims inherit the
source material and use flat shading. Source cap seams and creases map to the
corresponding inset cap edges. Basic extrusion walls retain their existing unit
UV0 chart and endpoint UV1/color transfer; they also use flat shading. See runtime
`describe_operation` for each operation's request shape and named roles.

For mixed regions, [normal extrusion](extrude-normal-region.md) counts the full
vector area of each selected incident face once per vertex. Changing the authored
face partition can change that normal field. [Frame-based curved extrusion](curved-region-extrude.md)
retains its authored frame semantics. Neither operation accepts arbitrary n-gons,
multiple boundaries, disconnected selections or automatic self-intersection repair.

## Workflow checks

The [frozen fixtures](examples/core-primitive-composition/manifest.json) cover:

- Bevel-first attributed box: connected edge bevel → author UV1/colors → inset →
  extrude → further inset.
- Original attributed box: inset → extrude succeeds, but the subsequent bevel
  rejects protected seams created during UV authoring. Its frozen final acceptance
  remains incomplete; the bevel-first variant is a separate fixture.
- Concave profile: profile extrusion → wall inset, with convex-only inset rejection
  on the concave cap.
- Concave region: inset the actual L-shaped cap → extrude, with analytic volume
  **14.515625** for the authored dimensions.
- Curved mixed sheet: curved-region inset → curved extrusion → triangulate one quad →
  variable shell → ordinary extrusion → normal extrusion of a triangular cap pair.
- Curved bridge: bridge two loops → continued material edit; the authored shell
  extension remains a precision-bound rejection with no publication.

Run the checked-in verifier with a fresh output directory:

```sh
python3 scripts/verify_core_primitive_composition.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/my-core-composition
```

The verifier checks each stage, count-checked program targets, independent topology
and volume expectations, fields, private preview/discard, parameter regeneration,
replay, rejection atomicity, undo/redo and native reopening followed by regeneration.
Both mode requires actual GPU execution and exact CPU/GPU stage meshes and GLB bytes
for successful outputs, plus matching rejection signatures. The earlier retained report is `partial` because the original attributed-box
acceptance was unfulfilled. The driver now requires full acceptance by default;
use `--expect-protected-seam-rejection` only to reproduce that historical check
with an older binary.
See retained results (`artifacts/core-primitive-composition/README.md`, archived) for the
specific hardware, binary and limitations; this is a bounded fixture suite, not
universal composition support.

These are extensions of existing operation input domains, with no new native wire
shape. Current-engine native recovery is tested. Older engines can represent the
stored meshes but may reject fresh edits or regeneration using the broader domains;
opening a snapshot is not proof of support for every stored construction step.
The separate precise f64 path and its narrow operation set are unchanged.
