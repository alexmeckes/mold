# Readability cleanup — verification

Recorded October 24, 2026. This pass reorganizes existing code and documentation;
runtime optimization remains paused. The baseline is commit
`0fbfb6fd2191a9202d1479a305ce11fe6fcf30c2` and its retained
[quad-route workflow](../quad-bevel-routes/verification.md).

Three Sol 6.1 agents handled the route planner, document adapter and verification
driver. The root reviewed the edits, simplified the crate READMEs and ran the
integration and differential checks described below.

## Changes

The route planner's former single large `build` function now calls four private
phases in order: topology validation, profile-section sampling, face construction
and audits, and semantic output publication. Private phase state makes data flow
explicit. Route controls separate profile validation, width resolution and pole
resolution, with the existing order of validation and arithmetic retained.

The document adapter now names and explains its controlled/terminated conversion
helpers, including why unused placeholder values preserve existing evaluation and
error order. Existing tests moved unchanged into a child module. The Python driver
separates independent cage/shell/subdivision checks, rollback/history checks and
executor comparison. It retains request order, failure assertions and report keys.

The model and document READMEs now lead with invariants, execution boundaries and
source maps; the feature index remains the source for modeling families and their
individual contracts. No new modeling feature, wire format or capability was added.

Review caught and restored a diagnostic accidentally changed during variable
renaming. All quoted route/control literals were compared to the baseline, and
final source hashes were recorded after review. No retained earlier evidence was
modified. See the [review manifest](review-manifest.json).

## Interface and rejection comparison

The root queried the old and refactored release binaries with explicit reference
execution. The **complete schema bundle and focused route contract match exactly**.
All **22 rejection cases** also return exactly the same JSON diagnostics, errors
and revision zero. These cover malformed profiles, widths, support controls,
missing endings, transition/pole bounds, unsampled poles, and combined invalid
inputs that exercise validation precedence. See [comparison results](api-comparison.json)
and the [original discovery responses](baseline-discovery.json.gz).

## Forearm workflow comparison

The root reran the complete workflow on explicit CPU reference and **Apple M5 Pro /
Metal**, including private preview, commit/replay, regeneration, expected late
failure, rollback, undo/redo and native reopening. Both executors passed.

All **ten mesh snapshots** (final plus four stages on each executor) and **ten GLB
exports** are byte-identical to the pre-cleanup retained files. The stage and
workflow reports match too. This covers entity IDs, positions, connectivity,
attributes and exported geometry. The final result remains **3,296 closed quads**;
existing pinching and tight-shell limitations are unchanged. No new visual-quality
or performance claim is made. GPU recipe execution still includes CPU planning
and validation.

See [workflow results](workflow-summary.json) and the
[before/after hashes](workflow-comparison.json). The new meshes and exports stay
in ignored local output; the identical baseline files remain retained in
[quad-bevel-routes](../quad-bevel-routes/verification.md). The prior glTF validation
applies to those identical bytes; glTF Validator was not rerun during this cleanup.

## Checks and executors

The root's [full workspace gate](check/summary.json) passed **1,565 Rust tests,
zero failures and one existing ignored manual diagnostic**. Formatting, strict
workspace Clippy, **31 Python tests**, release CLI build and explicit-reference /
actual-Metal smoke all passed. Smoke meshes match exactly. The gate and workflow
binary hashes match the [API comparison](api-comparison.json).
See the [Rust test log](check/tests.log) and [Python test log](check/runner.log).

The geometry agent also ran nine focused route/ending tests on CPU reference;
the document agent ran five focused adapter tests with the test-reference executor.
The Python agent ran driver compilation and `--help`; the root ran the complete
driver on both executors after review. Root final formatting and source-fingerprint
checks passed, along with [local Markdown link checks](documentation-check.json).
No new unit tests mirroring the refactor were added; existing tests were retained.

Pinned Rust 1.98.1 and the existing Cargo.lock were used. Release verification used
`CARGO_PROFILE_RELEASE_LTO=off`, as recorded by the runner; Cargo profiles and
runtime optimization work remain unchanged.

## Reproduce

Run from the workspace root with the pinned toolchain and committed lockfile:

```sh
python3 scripts/check.py gpu --out artifacts/local/my-readability-gate
python3 scripts/verify_quad_bevel_routes.py --out artifacts/local/my-readability-workflow
python3 artifacts/readability-cleanup/check_diagnostics.py target/release/mesh-cli artifacts/local/my-readability-diagnostics.json
```

Use fresh output paths. The differential diagnostics script uses the checked-in
basic route program and checks rejection with unchanged published revision. Compare
its output to [baseline diagnostics](baseline-diagnostics.json). The original
binary and large protocol/native ledgers remain in the ignored local run under
`artifacts/local/readability-cleanup-1`; they are not copied into retained evidence.
