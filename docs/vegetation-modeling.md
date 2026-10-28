# Vegetation constructors

Four independent native constructors extend the owned modeling stack:

- [Branch network](branch-network.md): one upright planar Y, shared central seams,
  multi-station arms and authored radii. This is a bounded fork constructor, not an
  arbitrary tree growth or multi-fork graph system.
- [Leaf blades and fronds](vegetation-leaves.md): sampled leaf disks with width,
  camber and twist; joined frond sheets with paired or alternating leaflets.
- [Root flare](root-flare.md): one lobed radial solid or open-top shell with a
  circular polygonal trunk collar.

Each supports a typed Rust/direct `Operation` and independent Scalar program
`Action`. Use `describe_operation` for `branch_network`, `leaf_blade`, `frond` or
`root_flare` to obtain the current bounds, named outputs and complete schemas.
Direct operations use `{"kind":"leaf_blade","parameters":{"params":...}}`;
program actions use `{"kind":"leaf_blade","params":...}`. There are no same-named
face-selection mutation wrappers. Continuous controls compile through f64 Scalar
arithmetic; sampling counts and topology choices are literal. Opening, mutating
and regenerating these constructors requires `vegetation_v1` in native checkpoints,
including nested programs, historical content and abandoned request ledgers.

Authored inputs are f64 and published geometry is ordinary f32. These constructors
check represented geometry and reject collapses/intersections; they do not certify
an analytic surface or an extrusion-specific dimension-relative fidelity bound.
Existing extrusion precision guards are unchanged. The branch constructor separately
audits its authored f64 triangles and represented triangle orientations. Leaf/frond
construction rejects triangle-normal reversal during representation. Use named
revision-scoped outputs and lossless u64 IDs.

New geometry has deterministic UV0 and explicit materials. Leaves and fronds are
open sheets: explicitly choose double-sided materials for intended two-sided
foliage rendering. UV charts are not a packed atlas. The branch fork and root flare
are separate closed bodies when capped; assembly contact does not weld them.
The root flare's optional open collar supports later explicit boundary construction.

The earlier [stylized tree recipe](tree-controls.md) remains available unchanged.
The [woodland workflow](environment-woodland.md) exercises the new native primitives
beside the existing house, with altered vegetation controls and unchanged building
geometry. CPU topology planning and validation remain separate from configured GPU
recipe construction. Optimization stays paused.
