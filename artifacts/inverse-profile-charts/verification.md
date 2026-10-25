# Inverse profile chart verification

Acceptance is partial. The bounded inverse chart and station-preserving dimensional
guides are implemented. All 45 original mouth samples reconstruct and pass band
validation, but the original panel still cannot publish its coarse targets within
the unchanged world-f32 placement bound. Its 2,890-sample surface-quality gate,
finished shell and production precise-coordinate workflow remain unfinished.
Optimization is paused.

## Checks run

Root ran the pinned Rust 1.98.1 toolchain with the committed lockfile and
`CARGO_PROFILE_RELEASE_LTO=off`. Sol 6.1 agents implemented the changes and ran the
recorded Python/CLI workflows; root reviewed the code, built the executables and
ran the Rust tests and integration gate.

- **42 distinct routine Rust tests passed**: 28 dimensional model tests, one spatial
  precision regression, 12 dimensional document tests and native capability-order
  verification. The last document test exercises eight parameter edits and native
  recovery through the unchanged legacy mapping.
- **Three manual Rust diagnostics passed**, explicitly running ignored tests for
  all original mouth inverses, all original ideal coarse targets, and both synthetic
  precision controls. Together with the routine checks this is **45 distinct Rust
  tests executed successfully**. Repeated filters are not counted twice.
- **110 Python tests passed**, including independent inverse, correspondence and
  coarse placement/orientation checks.
- The [quick gate](verification/quick/summary.json.gz) passed formatting, strict
  workspace Clippy for all targets, release CLI build and explicit-reference
  protocol smoke. The full workspace runtime suite was not rerun.
- The final CLI synthetic small-motion workflow passed on explicit reference and
  actual **Apple M5 Pro / Metal**, including complete indexed-mesh and GLB byte
  equality, preview/commit, replay, undo/redo, native reopening, exact parameters,
  boundary/exterior preservation and background-miss rollback. The repository's
  independent GLB importer was used; no external validator was run for this slice.

Raw test logs are retained under `verification/`. An initial model run had a test
fixture missing its polygon hole name; that fixture was corrected, validated before
use and its specific chart rejection then passed. Formatting and one Clippy range
loop finding were corrected before the passing quick gate. No geometry tolerance
was relaxed to resolve any test failure. The nominal blend-2 synthetic placement
failure is an explicit rejection regression, not reclassified as a success.

## Original panel and executor scope

Both recorded original runs use the same source, 242-face selection, dimensions,
45 mouth samples and nine physical bands. Reference and Metal-configured sessions
reject atomically at coarse target placement, before candidate recipe execution.
Thus these runs demonstrate consistent rejection and recovery; they do not
demonstrate GPU construction or backend equality of an original candidate.

The independent coarse audit reproduces all 484 stored-diagonal triangles. Source,
ideal and rounded minimum feature scales agree and no triangle orientation fails.
Ten of 208 targets exceed the world-f32 coordinate bound. Per-vertex anchored
residual arithmetic passes those placement checks, but this does not establish
production storage, contact validation, attribute transfer, persistence or GPU
execution of precise coordinates.

The passing synthetic control explicitly sets blend length to 1024, preserving its
source and other dimensions. It makes nonzero represented edits and exercises the
API; it is not a substitute for nominal shape fidelity or the original panel.

## Build provenance

Original rejection runs and the first synthetic workflow used CLI SHA256
`7bb010927bd8bbb036a10504a77a1a0170e4482d3fe5489e34f703b1aae41eac`.
After an iterator-only Clippy correction, the final CLI SHA256 is
`54661994cc2d0bfa97249d3ca0b69e188382977951df58991a99ce62ec29113d`.

The final model diagnostic reproduces every original mouth and coarse target
exactly: see [arithmetic comparison](verification/final-arithmetic-comparison.json.gz).
The final CLI synthetic workflow also reproduces the prior complete meshes and
GLBs exactly on both executors. See [final workflow](synthetic-final/summary.json.gz)
and [snapshot comparison](synthetic-final/prior-snapshot-comparison.json.gz).
All retained payloads have transport and uncompressed hashes in [manifest.json](manifest.json).
