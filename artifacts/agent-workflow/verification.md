# Agent workflow verification

Implementation: `5783fa9` on
`codex/agent-modeling-workflow`. Optimization remains paused.
The frozen release executable SHA-256 is
`9e80148045441a088d02739f098bbb291c75a4f5041966a95de1dca4ab89f1e0`.
[Source hashes](source-manifest.json) identify the implementation inputs.

## Scope and review

Sol 6.1 workers implemented structured diagnostics/preflight, shared count-checked
semantic targets, transaction goals, and the Python client and fixture baseline.
The parent integrated focused discovery, candidate inspection and viewer overlays,
reviewed the implementation, and ran acceptance checks. Goals check the final
private candidate before publication. Preflight uses the actual CPU planner/oracle;
it explicitly does not certify the configured GPU executor.

Review fixed premature preview-token consumption when a request was rejected
locally before sending, protected the public bending evaluator against malformed
meshes, and corrected test assumptions about reserved allocator IDs and replay
receipts. The first broad check stopped at two Clippy findings; both were corrected.
The initial baseline incorrectly required bit-identical sweep coordinates; its
failed result is retained in [attempts](attempts/initial-baseline-summary.json.gz).
No geometry algorithm or tolerance was changed to pass that comparison.
The next full gate exposed a recursive Boolean action schema reference; focusing
now retains and rebases its original enum root. The expanded all-operation schema
test and [final JSONL discovery check](final-discovery/summary.json) pass.

## Six-fixture scripted baseline

The [final baseline](baseline/summary.json.gz) ran the frozen executable from the committed
implementation (with only new evidence files untracked), on explicit CPU reference and Apple M5 Pro / Metal.
All twelve scenarios pass: mounting plate, bent hollow tube, sci-fi doorway,
forearm housing, head cage, and precision/recovery box.

Each scenario covers count rejection, rejected final-candidate goals, preview
discard, stale commit rejection, explicit recovery, exact request retry and native
continuation. The final independent Python grader checks geometry, closed-edge
incidence where required, material changes, fixed positions and retained fields.
These are material-edit/recovery scenarios on retained fixtures; they do not grade
new asset construction or visual quality.

Five final CPU/Metal meshes match exactly. The tube has exact IDs, topology and
attributes, with 20 differing vertex positions, maximum coordinate difference
`4.76837158203125e-7` and maximum vertex displacement `5.339525004377638e-7`.
Only that fixture uses the existing sweep test's strict per-coordinate `<2e-6`
bound; the other five still require exact equality. [Parity review](parity-review.json)
also checks that a changed material, a coordinate at the exclusive bound, and a
nonzero difference without the sweep contract reject.

The controller makes 24–26 calls per scenario, including three intentional rejected
requests (four for precision). It requests `get_mesh` once for the independent grader,
but also receives **three detailed prepare snapshots**. These counts are not a claim
of zero full-mesh transfer. This is a scripted contract baseline, not a model-success
benchmark or a Blender comparison.

## Public-client modeling trial and viewer

Before the schema-discovery fix, one non-blinded Sol 6.1 worker constructed a box and extruded its top face by 0.5
using public discovery and the SDK, semantic targets, exact bottom pins and topology
goals. It made 17 CLI calls with one invalid discovery call, no mutation retries and
no tolerance changes. [Trial report](agent-trial/trial-report.json) and the
[transcript](agent-trial/transcript.jsonl.gz) retain the caveats and actual executor.
The parent [independently graded](agent-trial/independent-grade.json) the final raw
mesh: 12 vertices, 20 edges, 10 quads, closed oriented edges, exact bottom corners,
2×2×2.5 bounds and volume 10. The GLB has zero validator errors or warnings.
This single trial does not establish a general success-rate advantage.

The runnable Python example passes separately on CPU and Metal. Its 0.25 extrusion
has exact matching logical meshes, byte-identical GLBs and independently measured
volume 9. Both GLBs validate without errors or warnings.
[Comparison](example/comparison.json) and [candidate screenshot](example/gpu/candidate-review.png)
record the result. Browser review confirmed green pin markers, cyan target coloring,
the private-candidate badge, and unpublished scope in picked face references.

## Repository checks

[Full workspace gate](check/summary.json): **1,446 Rust tests passed,
zero failures and 1 existing ignored diagnostic**. Formatting, strict workspace
Clippy, release build, and explicit-reference/actual-Metal protocol smoke all pass.
The smoke compares its final logical mesh exactly. The gate rebuilt the same
executable hash as the frozen baseline.
Final Python checks: **31 passed**, including seven SDK transport/recovery tests.
[Documentation checks](docs-check/summary.json) resolve 331 local links/anchors and
execute the SDK README example with the frozen executable on explicit reference.

## Reproduction and limits

Run from the workspace root using the pinned toolchain and fresh ignored outputs:

```sh
python3 scripts/check.py gpu --out artifacts/local/agent-workflow-check-new
python3 scripts/verify_agent_workflow.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/agent-workflow-baseline-new
PYTHONPATH=sdk/python python3 docs/examples/agent-workflow.py \
  --binary target/release/mesh-cli --gpu --out artifacts/local/agent-example-new
```

The check uses recorded `CARGO_PROFILE_RELEASE_LTO=off`. GPU execution means wgpu
recipe construction plus CPU topology planning and validation, with no silent
fallback. Structured numerical diagnostics cover instrumented validators; legacy
details remain explicitly unknown. Goal checks are not a solver. Region differences
require targets to resolve in both snapshots; candidate-only outputs can be viewed
but cannot name a two-snapshot region difference. Response schemas are only published
where discovery says they are available. SDK response timeouts do not bound a child
that stops reading stdin. A pending response prevents context-exit discard until
recovery. No performance or broad agent-success claim is made.

Large retained JSON/JSONL logs are losslessly gzip compressed. Viewer/native files
are snapshots, and captured preview tokens are not reusable authorization.
