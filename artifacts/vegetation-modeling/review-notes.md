# Vegetation review notes

Sol 6.1 agents implemented the four geometry modules, feature guides, focused
reference/GPU tests and independent Python geometry oracles. The root agent
integrated direct/Scalar/native/discovery APIs, authored the woodland recipe,
reviewed changes and ran combined verification. Optimization is paused.

- The first branch prototype borrowed the extrusion-specific dimension-relative
  displacement guard. Before the woodland controls were frozen, review selected
  ordinary f32 represented-validity semantics for this new constructor. It keeps
  full authored/represented intersection audits, noncollapse, orientation and
  incidence checks; existing extrusion guards are unchanged. The unchanged GPU
  branch fixture passes. Initial and passing GPU logs are retained.
- Leaf/frond representation now rejects triangle-normal reversal relative to
  ideal f64 positions, with a far-coordinate regression.
- Branch discovery now states its 8192 source/16384 combined vertex/face budgets.
  Surface intersection rejection does not certify containment or Boolean union.
- Leaf discovery now requires nonzero consecutive centerline segments. A model
  regression verifies a valid cambered sheet with repeated nonadjacent centers;
  the previous metadata incorrectly forbade every repeated center.
- Root volume is checked by integrating polygonal cross-section area over sampled
  slabs. Although an individual sector differs from its triangulated counterpart,
  the discrepancy telescopes to zero around each ring: all rings share uniform
  angular stations, a common circular collar radius and one scalar taper. This
  remains valid for asymmetric and overlapping lobes. Full ordinary mesh validation
  also rejects represented intersections for root, leaf and frond geometry.

## First combined attempt: verifier representation mismatch

[Attempt 1](attempt-1/summary.json) passed the independent house and all vegetation
geometry checks, then failed `actual_frame == authored_frame`: the existing
`mesh-model::assembly::Frame` serializes f32 components, while Python recipe
controls retain f64. Tree Z was authored as -0.033125 and resolved as
-0.03312499821186066. Its resolved rotation was exact identity.

The verifier now proves each component is the nearest-even representable f32
using exact rational distances to neighboring floats. It does not mutate or
round the authored f64 target. Translation and attachment positions still have
the original 0.0002 tolerance. Authored rotations retain 1e-12 orthogonality;
represented rotations use the existing engine Frame 1e-5 contract. This corrects
an unsupported exact-f64-frame assertion, not an engine precision guard.
The initial assertion is not claimed to pass. New negative calibrations reject
one-ULP edits, wrong ties and wrong signs. The corrected checker also passes the
exact original captured assembly, as recorded in
[recovery](checks/integration/placement-checker-recovery.log).

Controls, point/UV/area/volume tolerances, source geometry and represented
construction algorithms did not change between the combined attempts. Later
source differences are discovery text, a regression test and the checker correction.

## Second combined attempt: revision-scoped ID comparison

[Attempt 2](attempt-2/summary.json) completed both CPU cases, including independent
geometry, placement, export, preview/commit/replay, undo/redo and native recovery.
The postcondition then incorrectly required identical house entity IDs across
`replace_program`. The existing API deliberately allocates fresh IDs when it
replaces a construction program. No model defect was found.

The corrected comparison proves a single uniform allocation offset (8891 in this
fixture), remaps vertex/face/edge IDs and face-owned attributes through that exact
bijection, and compares all geometry, winding, connectivity, UVs, seams, creases,
pivots, sockets and instance placements without numerical tolerance. It excludes
only the allocator high-water mark, which belongs to the complete document.
The assertion of identical IDs across replacement is not claimed to pass.
Exact source IDs are still required between CPU and GPU within each case, and
between saved and reopened content. Negative calibrations reject position/UV
changes as small as 1e-12, reversed winding and changed creases. The new checker
passes the original attempt 2 captured assemblies:
[recovery](checks/integration/house-checker-recovery.log).

Only the verifier and its calibration tests changed after attempt 2. No Rust code,
release binary, controls, geometry or geometric tolerance changed.
