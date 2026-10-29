# Sampled path shaping verification

**Passed:** baseline and changed service-corridor variants on explicit CPU reference
and actual Apple M5 Pro / Metal, with exact source meshes, entity IDs, assemblies
and GLB bytes. Optimization remains paused. The [feature guide](../../docs/path-shaping.md)
and [program fixture](../../docs/examples/path-shaping/program.json) describe the API.

The fixture joins exactly compatible polyline endpoints, rounds the corner with an
explicit circular radius, offsets two rails, opens one rail at physical sampled
path distances and deforms an existing ribbed panel along the same named path.
Changing `radius: 0.75 -> 1.0` and `opening_width: 0.6 -> 1.0` regenerates dependent
coordinates. The unrelated part keeps exact geometry, connectivity, attributes and
placement under fresh allocation IDs. Components remain separate: no welded
contact or general collision clearance is claimed.

The [frozen run metadata](workflow/run-metadata.json) records **948 source hashes**,
the release executable hash and unchanged position/volume bounds of **0.0002**
before the first native request. The driver and a separate post-run audit verified
all frozen hashes and the binary. The [summary](workflow/summary.json) records exact
executor agreement. [CPU baseline](workflow/reference/baseline/full-viewer.html),
[CPU changed](workflow/reference/changed/full-viewer.html),
[Metal baseline](workflow/gpu/baseline/full-viewer.html) and
[Metal changed](workflow/gpu/changed/full-viewer.html) viewers are retained with
GLBs, compressed native checkpoints and exact protocol journals.

| Independent check | Result |
| --- | --- |
| f64 circular samples, offsets and distance split stations | Pass, fixed 1e-12 position/tangent/length bound |
| Every sweep station/section and deformed ribbed-panel vertex | Pass; maximum position error **3.888252408046355e-6** |
| Independent closed-shell volume integration | Pass; maximum volume error **9.844870284547724e-7** |
| Oriented incidence, topology and components | All six parts closed, single-component and Euler characteristic two |
| Ribbed panel | **200 vertices, 594 edges, 396 triangles**; existing 0.12-high rib retained |
| Physical opening width | Baseline **0.5999984741210938**, changed **1.0**, fixed 0.0002 error bound |
| Sampled world-Z conduit/rib gap | **0.02000000700354576**, authored 0.02 relation under fixed 0.0002 bound |
| Deliberate 0.01 vertex displacement | Rejected for every part in both variants/executors |
| Presentation frame perturbations | Negative translation and rotation regressions reject; resolved frames match authored nearest-f32 values |

The gap check transforms actual component extrema through their resolved frames;
it is a finite sampled vertical-separation check, not general collision proof.
Each executor/case report records private preview/commit, idempotent replay,
replacement regeneration, live undo/redo and replay after save, exact current-state
native reopening and GLB export. Current-state copies intentionally retire history.
Focused native/document tests separately cover ledger capability guards, full-history
recovery and further parameter regeneration.

## Completed focused verification

The [scope manifest](checks/scopes.json) labels each executor and scope. The
[focused command results](checks/focused-results.json) record successful release
commands. Release checks used `CARGO_PROFILE_RELEASE_LTO=off`; repository profiles
were not changed.

| Check | Retained evidence |
| --- | --- |
| 5 sampled-path geometry tests | [log](checks/path-geometry-final.log) |
| 6 CPU deformation tests | [log](checks/deform-final.log) |
| 16 CPU document/resource tests | [log](checks/document-final.log) |
| 1 actual Apple M5 Pro / Metal test, 26.18 seconds after compilation | [log](checks/gpu-final.log) |
| 3 CLI discovery/inspection tests | [log](checks/cli-tests.log) |
| 2 path-capability ledger tests | [log](checks/native-tests.log) |
| 1 released-prefix migration and 1 capability-order test | [prefix](checks/native-prefix.log), [order](checks/native-order.log) |
| 1 semantic-schema test | [log](checks/schema-contracts.log) |
| Complete quick integration: formatting, **317 Python tests**, strict workspace all-target Clippy, release build and reference smoke | [summary](checks/quick/summary.json) |
| Direct open-path sweep example, explicit reference, 8 vertices | [request/responses](checks/direct-open-path-example.json) |
| Named-path repetition smoke, CPU reference and actual GPU; exact 24 vertices/18 faces and three independent stations (0.25, 2, 3.75) under 1e-6 | [request/responses](checks/path-repeat-consumer.json) |

The GPU test compares the baseline and parameter edit with explicit CPU reference,
checks stable panel vertex/face/edge IDs and exact face/edge attributes across
deformation, and re-resolves the unrelated named output before a bijective
fresh-ID comparison. Paired CLI workflow results additionally prove exact meshes,
IDs, assemblies and GLB bytes for the frozen fixture.

The full workspace runtime suite was not rerun. Visual review was unavailable
because local browser use is disabled in Work settings; no visual acceptance is
claimed. No performance improvement or analytic/continuous-curve guarantee is claimed.

## Earlier development and failed checks

The earlier [explicit-reference development summary](development/reference-presentation-015/summary.json),
[frozen metadata](development/reference-presentation-015/run-metadata.json),
[driver log](development/reference-presentation-015/driver.log) and exact reports/
protocol journals remain unchanged. That presentation used conduit world Z=0.15:
its bottom at 0.09 overlapped the panel rib top at 0.12 by 0.03. The earlier driver
did not claim collision clearance. The final assembly uses Z=0.20 and the added
0.02 sampled vertical-gap check. Source meshes, radius and opening controls were
not changed for this presentation correction; earlier results are not rewritten
to claim the later gate passed.

An initial fixture count assumed quadrilateral sweep walls. The constructor emits
two triangles per wall span. The final fixture keeps all 25 authored stations,
triangulates only its two named caps, and joins those 12 triangles with 384 existing
wall triangles through count-checked semantic targets. A temporary 16-ring
alternative was abandoned. Its debug GPU run reported Apple M5 Pro / Metal and was
canceled with exit 130 before completion; no standalone log was retained, and no
fabricated or reconstructed command log is supplied.

The initial [strict Clippy failure](development/initial-check-failures/strict-clippy.log)
is retained beside its corrected pass. The [first quick run](development/initial-check-failures/quick-1-summary.json)
stopped at formatting and retains its exact diff. An initial
[direct-example request](development/initial-check-failures/direct-example-envelope.json)
used `kind` instead of `command` in the nested document command and rejected at
revision zero. Correcting that client envelope passed without an implementation
change. These failed checks remain separate from final acceptance.

[sha256.json](sha256.json) covers every retained file except the manifest itself.
