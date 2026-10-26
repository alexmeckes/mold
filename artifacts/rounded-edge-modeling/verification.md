# Root review and verification

GPT-6.1 Sol agents implemented seam-aware fillets, bounded crease handling and the
frozen enclosure verifier. Root integrated operation admission/metadata publication,
reviewed the changes, added the combined GPU test and ran the checks below.
Optimization remains paused.

## Accepted workflows

The [final report](workflow/summary.json) records two accepted programs on explicit
CPU reference and **Apple M5 Pro / Metal**: attributed box → partial/complete fillet
→ inset panel → extrusion. All complete stage meshes, radius-regenerated meshes and
final GLB bytes agree exactly. Recipe construction uses the GPU; logical planning
and publication validation still run on the CPU.

Independent baseline-radius geometry checks cover 24 cylindrical-miter points and
120 normalized spherical-octant points. Maximum coordinate errors are respectively
4.020027444262553e-8 and 5.508224787398319e-8 against the frozen 2.5e-7 bound. The
changed radius is checked independently again before downstream edits. Retained
planar UV0/UV1 chart errors are zero for both fixtures. Both finish as closed,
oriented connected Euler-2 meshes with the analytically derived counts and exact
uniform RGBA/material. Nonconstant/discontinuous colors are covered separately by
model tests, not by these uniform-color programs.

Preview/discard, request replay, parameter regeneration, invalid-parameter atomicity,
undo/redo, native reopening and continued editing pass. Export follows recovery and
therefore represents the reopened changed-radius final mesh. No browser visual
quality review or analytic smooth-surface guarantee is claimed.

## Checks actually run

Cargo used the pinned Rust 1.98.1 toolchain, committed Cargo.lock and
`CARGO_PROFILE_RELEASE_LTO=off`. Root executed all Rust checks and workflow runs.

| Check | Result | Evidence |
| --- | --- | --- |
| Model: angled/mechanical modeling, bevel, seam bevel, seam fillet and rounded crease | 39 passed | [model-2.log](checks/model-2.log) |
| Document: angled/mechanical programs, regeneration, history and native recovery | 4 passed on reference | [document.log](checks/document.log) |
| Existing angled/mechanical GPU regressions | 2 passed on actual GPU | [gpu.log](checks/gpu.log) |
| Combined attributed/creased bevel and fillet GPU publication | 1 passed; five operation variants compared exactly | [gpu-creased.log](checks/gpu-creased.log) |
| Seam fillet after test-only iterator cleanup | 4 passed, repeated subset | [model-fillet-final.log](checks/model-fillet-final.log) |
| Standard quick | 170 Python tests, format, strict workspace/all-target Clippy, release CLI build and reference smoke passed | [summary](quick/summary.json), [Python log](quick/runner.log) |
| Frozen enclosure suite | 2 passed per executor, exact stage/regenerated mesh and GLB equality | [summary](workflow/summary.json) |

There are **46 distinct focused Rust tests**. Additional model-fillet runs repeat
subsets; they are not added to that count. The full workspace runtime suite was not
rerun. Strict workspace Clippy establishes compilation/lint coverage, not runtime
coverage. No performance benchmark was run.

## Review corrections and retained failures

- Root review caught fresh chart marking that could mark edges between retained
  faces outside the edited region. The final helper requires an incident generated
  chart and scopes source seams to selected endpoints. A disconnected-component
  regression verifies unchanged remote edges and unchanged local UV0 behavior.
- Fillet position recipes become audited constants. Retained field interpolation
  and seam/crease restoration instead use independently preserved trim ancestry;
  no geometric proximity matching is used for metadata.
- The [first model run](checks/model-1.log) failed an exact untouched-edge assertion:
  the unit fixture had arbitrarily unmarked seams on a cube with discontinuous UV0.
  Existing whole-mesh UV0 seam detection marked those boundaries. The final crease
  unit fixture authors coherent affine UV0 before assigning mixed seam flags, keeping
  the same exact edge assertions, fractional values and 4-shortened/7-untouched
  expectations. Production seam detection and frozen workflow fixtures were unchanged.
- Historical seam/crease rejection tests now distinguish accepted cases from the
  still-rejected creased degree-two junctions. Width, precision, topology and contact
  checks were not loosened. Added tests verify generated color endpoint ownership,
  every generated chart interface, partial-channel rejection and both fillet paths.

The [baseline report](baseline/summary.json) records both frozen programs rejecting
at the attributed fillet step before the change, on reference and Metal. All frozen
program bytes and analytic gates are unchanged in the successful run.

## Contract and remaining limits

The five affected operations are `bevel`, `bevel_edges`, `chamfer_network`,
`fillet_edges` and `fillet_network`. Selected crease edges are consumed; exact
unselected source-edge descendants retain their crease values. Creased degree-one
or fully selected degree-three corners are supported; any incident crease at a
selected-degree-two junction rejects. Other rounding operations keep their own
contracts. Fillets remain bounded convex orthogonal constructions, not general
nonorthogonal, concave or variable-radius blends.

Retained faces use their own charts. Generated strip/corner colors use deterministic
lowest-parent original endpoint/corner ownership, without cross-chart averaging.
Generated UV1 equals generated UV0; partial optional-channel parent coverage rejects.
Legacy successful seam-free/channel-free spherical UV0 behavior is preserved. The
existing whole-mesh UV0-discontinuity seam scan remains in force.

No request shape or native wire capability changed. Stored native meshes remain
exact, but older engines may reject regeneration using newly accepted input domains.
The unrelated bridge-shell precision rejection and precise-path surface work remain
open. See [feature semantics](../../docs/rounded-edge-modeling.md).

Baseline commit: `c4e080b` (full hash in [provenance](baseline-provenance.json)).
Baseline immutable CLI SHA-256:
`f2b2e86e6e1f5d6d81925c7ea01e766cd4758fbffa53daa761286e3e26818bc6`.
Final immutable workflow CLI and quick CLI SHA-256:
`49f2a4ac03d9ad798850ae43ef3e518063220c6da05200e1d539eabef330fb60`.
Each workflow report also records its driver hash. Large protocol/mesh JSON is
losslessly compressed with uncompressed hashes in the corresponding `files.json`.
