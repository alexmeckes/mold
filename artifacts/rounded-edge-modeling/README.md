# Rounded-edge modeling evidence

Both frozen attributed enclosure workflows pass on explicit CPU reference and
actual **Apple M5 Pro / Metal**, with exact stage/regenerated meshes and GLB bytes.
See the [workflow summary](workflow/summary.json) and [root verification](verification.md).

| Workflow | Accepted composition | Final vertices / edges / faces |
| --- | --- | --- |
| Partial enclosure | Author UV1/colors → bottom-cycle fillet → top inset → panel extrusion | 32 / 60 / 30 |
| Complete enclosure | Author UV1/colors → complete-network fillet → top inset → panel extrusion | 128 / 316 / 190 |

Radius regenerates from .125 to .25. Independent circular miter and normalized
spherical-octant positions pass the frozen radius-relative 2e-6 bound, as do retained
planar chart checks, closed oriented topology, exact uniform colors and material.
Preview/discard, replay, invalid-parameter atomicity, undo/redo, native reopening
and continued regeneration pass. GLB exports represent the reopened changed-radius
final mesh; baseline final and regenerated mesh snapshots are retained separately.

The [baseline](baseline/summary.json) records rejection of both attributed fillets
on both configured executors before the change. The [program manifest](../../docs/examples/rounded-edge-modeling/manifest.json)
was frozen before new-engine execution; no authored inputs or gates changed.

Separate model tests cover nonconstant/discontinuous corner colors, generated chart
ownership, shortened seams, untouched components and bounded fractional-crease
transfer. An actual GPU test combines authored fields and creases across all five
affected operations. These establish bounded modeling support, not arbitrary
rounded junctions or a GPU performance advantage. Optimization remains paused.

Large JSON/protocol files are losslessly compressed; `files.json` maps original to
retained paths and records uncompressed SHA-256 values. No executable is committed.
Earlier retained milestones are unchanged.
