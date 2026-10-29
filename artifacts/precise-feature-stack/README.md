# Precise feature stack acceptance

The original baseline canopy passes a persistent thickness cycle
**0.1 → 0.12 → 0.1** on explicit CPU reference and actual **Apple M5 Pro / Metal**.
Optimization is paused. See the [feature guide](../../docs/precise-feature-stack.md)
and [exact run summary](canopy/summary.json).

## Scope and result

Each executor constructs and bakes the original source once, defines a shell and
its dependent rigid placement, previews/discards/commits thickness changes,
saves/reopens at changed thickness, exercises undo/redo, and edits back. Every
regeneration starts from the same immutable source. The original baseline source
shape and unrelated components remain fixed. This does not execute the older
multi-control `recipe(True)` experiment, general precise Scalar programs, source
editing or the unfinished original-panel/Y surface-fidelity milestone.

Both executors agree exactly on native mesh content/IDs, all output roles,
source snapshots, GLB bytes and normalized request sequences at all three stages.
Returning to baseline restores exact geometry, represented triangulation,
material/shading/corner/edge attributes and named output membership under an
explicit coordinate correspondence. Generated IDs advance; identity reuse is not
a requirement. The gutter and unrelated component retain exact IDs and typed
geometry/attribute values throughout. Logical f64 comparisons preserve all bits,
including signed zero; only typed f32 attribute fields are normalized by their
binary32 representation when comparing native and API decimal encodings.

Independent original position, area, volume, oriented topology and paired-normal
thickness gates pass at all stages. Each roof has 70 vertices, 136 edges and 68
quads, with one closed oriented component and Euler characteristic 2. Actual GLB
buffers and node transforms are decoded independently and checked for complete
oriented triangle membership, winding, represented diagonals and thickness.
Worst exported thickness residual is **1.4218709798452522e-7**, below the unchanged
**8e-7** gate. The mathematical export position tolerance remains **4e-7**; it
covers f64 evaluation of serialized transforms, with separate f32-consumer error
diagnostics. No arbitrary game-engine world-precision or visual acceptance claim
is made.

The `$base` provenance entry records retirement/restoration of IDs when returning
to the immutable source. It is document bookkeeping, not a GPU dispatch. The
following `roof` and `roof_stage` entries record the configured geometry executor.
Topology planning and publication validation remain CPU work; Metal runs the
existing compensated geometry recipes. This is not a performance benchmark.

## Verification

The [full workspace check](checks/workspace/summary.json) passes in one
`cargo test --release --workspace` invocation: **2,284 Rust tests passed, six
existing manual diagnostics ignored**, covering 443 test executables and doc tests
for six crates. CPU/actual-Metal integration smoke meshes agree exactly. The
[coverage summary](checks/coverage-summary.json) lists the ignored tests. The
final lint pass below includes the last test-only fixture and assertion changes.

- [Canopy summary](canopy/summary.json), [CPU report](canopy/reference/report.json),
  [Metal report](canopy/gpu/report.json), [frozen metadata](canopy/metadata.json):
  979 source file hashes and the executable hash verified after the run.
- [Document checks](checks/document/test.log): eight focused reference tests
  cover true f64 sources, source replay, nonuniform frozen weight mapping,
  invalid/foreign/stale previews, allocation high-water, source reset provenance,
  unrelated attributes, native corruption and the 256-expanded-operation bound.
- [API CPU/Metal check](checks/cli/metal.log): runs the complete reference lifecycle
  and then actual Metal, checking analytic weighted-shell and rotated-placement
  bounds, discovery/schema references, atomicity, recovery and exact agreement.
- [Final formatting, Python and Clippy checks](checks/final-lint/summary.json):
  formatting, 344 Python tests and strict workspace/all-target Clippy pass.
- [Runnable example](checks/example/report.json): eight reference requests pass.
- [Original precise compatibility](checks/legacy-original/report.json) and
  [prior shell/place compatibility](checks/legacy-surface-solids/report.json):
  retained old checkpoints reopen with exact typed geometry/attributes and native
  encoding. The latter independently compares exact resaved bytes.

The original native compatibility script is retained at
[verify-legacy.py](../precise-surface-solids/checks/verify-legacy.py); it was run with
a fresh output path and the new binary. Protocols retain the actual requests and
responses. [Retention audit](checks/retention-audit.json) records lossless gzip
conversions with uncompressed byte hashes. Existing earlier evidence was not
modified.

## Earlier attempts

[The first canopy attempt](development/stale-binary-canopy/summary.json) rejected
its provenance assertion because its executable had been built before the final
`$base` update while source compilation was queued. Its native receipt contains
only `roof` and `roof_stage`. The accepted run uses the rebuilt binary and checks
the complete reset and feature provenance. No fixture geometry or tolerance was
changed to pass that check.

The [initial document checks](development/initial-document-tests/test.log) passed
seven tests before the unrelated-component test was added. The
[following attempt](development/unrelated-fixture-failure/test.log) passed seven
and failed that new fixture setup because primitive creation requires an empty
mesh. The corrected fixture retains two disconnected faces from one box, edits
one and checks the other exactly. No production modeling guard was changed.
The standalone CLI reference log preceded the reset update; the later
`metal.log` reruns both reference and Metal and explicitly asserts `$base`.

## Reproduce

Use the pinned Rust toolchain from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_precise_feature_stack.py --mode both --out artifacts/local/my-feature-stack
```

The output path must be fresh. CPU-only diagnostic execution uses `--mode reference`;
Metal acceptance requires a real adapter and never silently falls back.
