# Root review and verification

GPT-6.1 Sol agents implemented profile-solid geometry, document/API integration
and the frozen workflow verifier. Root integrated and reviewed the changes, added
actual GPU coverage, corrected contracts/tests and ran the retained checks.
Optimization remains paused.

## Acceptance and precision limit

The [final report](workflow/summary.json) accepts the drafted, stepped and original
hollow enclosure cases on explicit CPU reference and actual Apple M5 Pro/Metal.
The original hollow shape combines a concave L outline, through-slot, drafted
wall, floor and horizontal lid seat. Its wall edit passes independent geometry
and recovery checks.

**Overall acceptance is partial.** The separately frozen combined-control case
changes wall .5→.625, top height 3.5→4 and lower draft offset .375→.25 together.
Its regenerated volume measures 171.6874958566494 against 171.6875: absolute
error 4.143350594176809e-6 exceeds the unchanged 2e-6 gate. Maximum point error
3.178914393942023e-7 passes the unchanged position gate.

The [precision diagnostic](precision-diagnostic.json) computes volume using exact
rational arithmetic on the represented mesh, obtaining error
4.143350554504839e-6. Every output point equals the nearest f32 representation of
its independent authored-f64 target. This identifies ordinary f32 representation
as sufficient to account for this failure; it is not a proof that every alternative
quantization or representation is impossible. No geometry was perturbed to fit the
volume, and no target, parameter, sample or tolerance was changed.

Reproduce the read-only diagnostic:

```sh
python3 artifacts/profile-solid-construction/precision-diagnostic.py \
  artifacts/profile-solid-construction/workflow-1/reference/hollow-controls/protocol.json.gz
```

The diagnostic replay matched the retained JSON exactly. Closing this fidelity gap
requires further precision work; the current implementation does not claim it is solved.

## Independent workflow checks

Section area is A(d)=106+54d for the frozen outline and slot. Piecewise integration,
including zero-volume horizontal ledges, gives independent expected volumes.
Explicit original supporting-line intersections provide all target coordinates.
Checks cover oriented edge incidence, connected vertex fans, components, Euler
characteristic, through-holes, material, complete colors/UV1, nonzero chart area,
parameter regeneration, replay, previews, invalid-edit atomicity, undo/redo and
native continuation.

All cases have one closed genus-one component. Drafted solids have V/E/F=20/30/12;
stepped solids 40/70/32; hollow enclosures 80/150/72.
The three fully accepted cases have zero expected-position error.
Separate model tests cover a floor-zero sleeve, which creates one component per
source boundary, nonuniform colors, nonorthogonal concavity and exact preservation
of disconnected attributed geometry.

All eight baseline/regenerated meshes and four final exports agree exactly between
CPU and Metal. Native continuation compares canonical content after revision-scoped
ID allocation. Exports follow native recovery and contain regenerated geometry.
CPU/GPU equality, valid topology and recovery remain separate from fidelity gates.
No visual review, general analytic solid guarantee or performance claim is made.

## Checks actually run

Root ran Cargo with pinned Rust 1.98.1, Cargo.lock and
CARGO_PROFILE_RELEASE_LTO=off. Cargo.lock and package versions are unchanged.

| Check | Result | Evidence |
| --- | --- | --- |
| New profile solids and previous offset/extrusion regressions | 20 passed on CPU reference | [model-3](checks/model-3.log) |
| Profile-solid tests after adding sleeve component assertions | 7 passed, repeated subset | [model-4](checks/model-4.log) |
| Direct/selection/program f64 rejection and transaction recovery | 3 passed on CPU reference | [document-1](checks/document-1.log) |
| Program f64 compilation and new native capability test | 2 passed; native test also counted in native suite below | [document-unit-1](checks/document-unit-1.log) |
| Full native test module | 111 passed | [native-2](checks/native-2.log) |
| Actual-device draft/step/hollow/sleeve with nonuniform fields | 1 passed, four constructions compared exactly | [gpu-1](checks/gpu-1.log) |
| Standard quick | 179 Python tests, formatting, strict workspace/all-target Clippy, release build and reference smoke passed | [summary](quick/summary.json), [Python log](quick/runner.log) |
| Frozen workflow | Three fully accepted cases plus one combined-control fidelity failure on each executor | [summary](workflow/summary.json) |

There are 136 distinct focused Rust tests. Repeated tests and the overlapping native
capability test are counted once. Agents ran the five focused Python oracle tests;
root reran them within the 179-test total. The full workspace runtime suite was not
rerun; strict Clippy is compilation/lint coverage, not full runtime coverage.

## Review corrections and retained attempts

- Generated side UVs were changed from degenerate XY projections to unit quad
  charts before workflow execution; planar caps retain XY charts.
- Reversed joins use OneThree while forward joins use ZeroTwo, preserving the
  physical diagonal used by the f64 triangle-altitude audit.
- Precision bounds include cavity floor spacing, outer/cavity and cross-station
  clearances, and wall minus shoulder width. A one-ULP surviving ledge rejects
  rather than rounding into contact. Original targets remain f64.
- The first interval must have positive height. Later horizontal hollow shoulders
  must be narrower than wall. These bounds are explicit in docs and discovery.
- [native-1](checks/native-1.log) had 110 passes and one failure: the static expected
  capability list omitted the appended capability. Root corrected that test list;
  production capability order/guards were already correct. The isolated order
  rerun and complete native rerun pass.
- [workflow-1](workflow-1/reference-failure.json) stopped at the combined-control
  reference volume failure. The final driver collects the same frozen quality
  failures while continuing recovery and both executors, retains separate gate
  results, exits nonzero and never marks failed quality as acceptance.
- The original fixture and manifest are unchanged. The combined-control fixture
  was separately frozen before its first engine workflow run.
- [Initial baseline](baseline-initial/summary.json) predates the added combined
  case; [expanded baseline](baseline/summary.json) includes both frozen manifests.
  Both use the previous binary on reference only and reject new API discovery.

## Contract and provenance

See [feature semantics](../../docs/profile-solid-construction.md) for all limits.
The three new operations preserve profile-ring correspondence through physical
miter sections; they do not repair topology. Source creases reject, corresponding
RGBA is copied, UV charts are generated, and outside components are exact.
New operations require profile_solid_construction_v1 across all native ledgers.

Section offsets, topology and precision audits run on CPU. GPU recipes construct
the mesh, followed by CPU publication validation. One Metal device was tested.
No optimization work was performed.

Baseline revision and binary hash: [provenance](baseline-provenance.json).
Workflow and final quick binary SHA-256:
25e0fcb4392de3ca55ca0d37b34881155c64ed244e6a50dd64c356fc4859fc84.
The driver changed only to retain failed quality while completing other checks;
both workflow attempts used this same immutable binary.
Source hashes are in [source-manifest](source-manifest.json); compressed evidence
hashes are in each files.json.
