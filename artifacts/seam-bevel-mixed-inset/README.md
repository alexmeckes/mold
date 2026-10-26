# Seam-aware bevel and mixed surface inset evidence

All three frozen workflows pass on explicit CPU reference and actual **Apple M5
Pro / Metal**, with exact stage/regenerated meshes and final GLB bytes.
[Final report](workflow/summary.json) and [root verification](verification.md).

| Workflow | Result |
| --- | --- |
| Unchanged original attributed box | Inset → extrusion → connected bottom bevel → further inset completes; 24 vertices, 44 edges, 22 faces; volume 36.37760416666666, within the original 36–36.5 bounds. UV1 and uniform RGBA remain complete. |
| Curved mixed sheet | Two triangles plus three quads can undergo surface inset and normal extrusion; final 25 vertices, 45 edges, 21 faces, connected open disk. |
| Triangulated shell skin | Exactly two front triangles can undergo surface inset and normal extrusion; final 26 vertices, 64 edges, 40 faces, closed connected shell. Outside geometry and fields remain exact. |

Every workflow passes named/count-checked program targets, private preview/discard,
replay, parameter regeneration, rejected-edit atomicity, undo/redo and native
reopening followed by regeneration. The [older six-case suite](core-reference/summary.json)
also passes on explicit reference, retaining its bridge-shell precision negative.
This is bounded workflow acceptance, not arbitrary-mesh support or performance evidence.

The [baseline report](baseline/summary.json) records all three pre-change failures:
protected-seam beveling and quad-only surface inset. Original box program bytes and
expectations are identical to the earlier fixture; new mixed/shell fixtures and
expected counts are frozen in the [manifest](../../docs/examples/seam-bevel-mixed-inset/manifest.json).
The [first new-binary attempt](first-attempt/failure.json) passes the original box
and mixed sheet, then catches a checker assumption about unmarked-quad triangulation.
The final checker verifies source front triangles before deriving shell normals;
no engine geometry, fixture values or tolerances changed to resolve that failure.

Native snapshots are unchanged, but surface-inset explicit quad caps now keep their
authored diagonals instead of retrying alternatives. Regenerating old explicit-diagonal
programs may differ or reject. [Baseline diagonal evidence](explicit-diagonal-baseline/responses.jsonl)
shows the historical choice. Incident bevel creases remain unsupported; fillet seam
rejection and the unrelated bridge-shell precision guard are unchanged.

Large JSON/protocol files are losslessly gzip-compressed. Each `files.json` maps
original paths to retained files and records uncompressed SHA-256 values. Baseline,
first-attempt and older-suite viewer/GLB copies are omitted; final workflow viewers
and exports are retained. Executables are not checked in. Optimization remains paused.
