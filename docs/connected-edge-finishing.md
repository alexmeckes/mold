# Connected edge finishing

This milestone adds connected straight chamfers with explicit junctions and
terminations, plus finishing for previously subdivided opening walls and both
ends of a bore. Optimization remains paused.

[Connected bevel](connected-bevel.md) accepts one connected edge network on closed,
trivalent planar neighborhoods. It supports convex and reentrant edges together,
two-edge junction panels, three-edge central triangles, and clean partial-chain
ends. Mixed-sign corners can require distinct offsets on an unselected edge;
the operation splits the retained edge and constructs an explicit transition.
Width is perpendicular setback within each incident face. This is a chamfer tool;
there is no circular profile or rolling-ball corner surface.

[Edited opening rims](edited-opening-rims.md) traverse complete matching quad bands
from an untrimmed mouth to the opposite named cap. A new rim can consume several
subdivision bands while preserving the opposite finished mouth. Each end may use
a different width and sampled cross-section. Corner joins remain miters. Arbitrary
triangulated bores and changing sampled corner counts are outside this contract.

Both operations have Rust, JSONL, selection and parameterized-program forms,
generated schemas, semantic output roles and native capability guards. Retained
charts follow the operation's documented interpolation policy; generated patches
have explicit chart/color policies. Remote geometry and attributes are preserved.
Existing bevel and opening-rim operations retain their separate contracts.

The armored hatch fixture (`artifacts/connected-edge-finishing/README.md`, archived) combines
a concave frame network, a closing rail with a partial chamfer chain, a removable
vented cover and repeated fasteners. Its two vents are subdivided before different
front/back rims are applied. Acceptance checks parameter replay, failed edits,
undo/redo, native continuation, GPU/reference parity, independent geometry and
attribute measurements, actual GLB buffers and Godot import.

Assembly places separate components together. This does not Boolean-union them,
provide a seal, or guarantee collision-free cover removal. Legacy extrusion and
loop cuts run before optional attribute authoring; their contracts are unchanged.

The verification record (`artifacts/connected-edge-finishing/verification.md`, archived)
includes measured geometry errors, actual export/import evidence and reviewed
limitations.
