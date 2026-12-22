# Editable robot wrist housing

The wrist program (`artifacts/wrist-primitives/program.json`, archived) combines four topology
primitives with a hollow wall and a separate protective dorsal rail. It uses semantic
queries and count-checked named outputs throughout; no generated numeric IDs are authored.
Optimization remains paused. The verification record (`artifacts/wrist-primitives/verification.md`, archived)
separates focused checks, reference execution and actual GPU evidence.

## Construction

1. Create a rectangular rail and apply a [tapered profile bevel](tapered-profile-bevel.md)
   along one edge. Its zero endpoint retains the original vertex; three terminal
   bands are genuine triangles. Move the finished rail above the body.
2. Create an open sixteen-sided forearm tube with two axial segments. Use
   [quad resampling](quad-resample-boundary.md) to reduce its end to eight vertices,
   retaining two explicit pins and the fixed sixteen-vertex opposite ring. The
   rebuilt collar contains 28 quads.
3. Create a smaller sixteen-sided socket. A [quad transition bridge](quad-transition-bridge.md)
   connects the eight-vertex mouth to the sixteen-vertex socket without changing
   either endpoint loop. It adds 28 quads and sixteen interior vertices.
4. Cut a [physical support loop](surface-support-loop.md) into the untouched forearm
   collar, 0.25 units from its internal root. This preserves its source triangles,
   adding shared rail/diagonal samples and mixed triangle/quad partitions.
5. Apply an outward [variable shell](variable-shell.md) of thickness 0.15 to the
   complete body surface. This shell publishes triangle skins and rims; the
   earlier transition topology remains inspectable through program-prefix snapshots.

The body is one closed oriented wall surface around a hollow interior with two
open ends, Euler characteristic zero and positive volume. The separate rail has Euler characteristic two. Together
the default and regenerated cases contain 283 vertices, 834 edges, 553 logical faces
and 562 rendered triangles. The fixture demonstrates mesh construction; the rail is
shown separately rather than treated as an attached, fitted assembly.

## Parameters and continuation

| Parameter | Default | Regenerated |
| --- | ---: | ---: |
| Forearm radius | 1.25 | 1.375 |
| Socket radius | 0.75 | 0.8125 |
| Support distance | 0.25 | 0.30 |
| Wall thickness | 0.15 | 0.1875 |
| Positive bevel width | 0.0625 | 0.09375 |

The program's bounds are authoring bounds, not a guarantee that every combination
satisfies geometric checks. Rejected regeneration leaves the published state intact.
The rail is beveled before other bodies are created because its bounded bevel
contract requires globally supporting incident planes. It is placed before tube
construction to avoid accidental surface contacts during intermediate edits.

`mouth.edges.loop` and `mouth.edges.opposite` drive the bridge and support cut.
Separate vertex targets identify the resampling seed/pins and bevel width groups;
the bridge resolves a separate second-loop target and scalar anchors. The support
operation resolves its own side-face target. All references resolve afresh during
regeneration. Use `describe_operation`/`schema` for the exact request shapes.

The driver (`artifacts/wrist-primitives/verify.py`, archived) independently checks source
perimeter membership, exact pins/fixed ring, joined boundary incidence, real quad
counts, support distance/source-facet membership/area, analytic removed bevel volume,
and paired shell thickness. It also checks preview isolation, replay, atomic
geometric rejection, undo/redo, native reopening and continued parameter editing.
Optional UV1/colors are covered by focused model tests; this fixture uses UV0/materials.
No general remeshing, smooth continuity, Blender parity or performance claim follows
from this workflow.
