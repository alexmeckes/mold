# Precise profile solids — review and verification

Sol 6.1 agents implemented authored-f64 profile construction, precise document/API
integration and the frozen enclosure verifier. Root reviewed the layers, added
actual-device and independent checks, corrected issues found during review, and
ran the final verification. Optimization remains paused.

## Accepted construction and editing

`precise_profile_solid` constructs drafted, stepped and hollow solids directly
from immutable authored f64 XY profiles with named holes. It appends to a precise
document without an ordinary f32 profile conversion. Precise stacks retain the
profile and expose same-kind height/draft, station, wall and floor edits. Every
edit regenerates atomically; downstream named targets remain count-checked.
Caps are triangles, sides are quads, and authored fields and unrelated geometry
are preserved under the [feature contract](../../docs/precise-profile-solids.md).

The [final paired workflow](workflow/summary.json) passes all four original cases
on explicit CPU reference and actual Apple M5 Pro / Metal: draft, stepped,
wall-only hollow and combined-control hollow. Eight executor/case runs cover
24 baseline/changed/returned stages. No original profile, parameter, expected
coordinate, volume or tolerance was changed.

The formerly failing combined edit changes wall `0.5 → 0.625`, final height
`3.5 → 4`, and lower draft offset `0.375 → 0.25` together, then returns to baseline
in the same precise stack. Changed volume is `171.68749999999994`, versus the
independent analytic target `171.6875`. Absolute error **5.684341886080802e-14**
passes the original **2e-6** gate; maximum point error is **8.881784197001252e-16**.
The represented solid has 80 vertices, 170 edges and 90 triangle/quad faces, one
closed oriented component and Euler characteristic zero. Triangulated caps change
face counts relative to ordinary logical holed faces, while retaining the solid.

The independent oracle uses the original supporting-line intersections and
section-area integral. It also checks winding, incidence, connected vertex fans,
components, fields, nonzero UV charts and every expected station coordinate.
Preview/discard/commit, replay, invalid apply/prepare atomicity, native reopening,
undo/redo and continued regeneration pass. Returning to baseline restores exact
geometry, attributes and named-role membership despite new generated IDs.

[Paired original-cycle checks](workflow/combined-controls-paired-equality.json)
and the full summary establish exact CPU/Metal mesh, attribute, output,
immutable-source, GLB and normalized-request agreement. Equality between executors
is separate from the independent geometry gates. CPU planning, triangulation and
publication validation remain explicit; this is not a GPU scaling claim.

## Verification scope

[Focused coverage](checks/coverage-summary.json) passes **47 Rust tests**:
23 CLI unit tests, 7 precise profile geometry tests,
14 precise feature-stack document tests, 1 ordinary profile-solid
comparison, and 2 precise-profile integration tests (reference and actual Metal).
**353 Python tests**, final formatting and strict workspace Clippy pass.
Independent [protocol smokes](checks/smokes/summary.json) pass on CPU and actual
Metal with exact mesh agreement. Test executables and the CLI are hash-pinned.

**No complete broad regression pass is claimed.** The [workspace attempt](attempts/workspace-interrupted-final/review.json)
was stopped after over an hour compiling unrelated integrations on a loaded host.
The [document suite](attempts/document-suite-interrupted/summary.json) was stopped
with its existing dimensional-Y edit/recovery test still active. The [model suite](attempts/model-suite-interrupted/summary.json)
was stopped with two existing junction/reconstruction tests still active. The
completed focused cases above provide this milestone's regression acceptance.
No original geometry input, expected target or geometry guard was changed.

The workspace runner did not reach its built-in smokes; the smokes above ran
separately on the frozen final binary. Compiler concurrency was temporarily reduced
without changing engine source or compiler optimization settings.

An [earlier direct document-test run](attempts/direct-test-binaries/summary.json)
picked up a cached executable predating the corrected error-message assertion.
The current-source precise feature-stack run supersedes that stale run. An empty
filter probe and a misspelled ordinary-profile test target are also retained as
non-acceptance attempts. An [alternate ordinary model build](attempts/ordinary-model-compile-interrupted/summary.json)
was stopped; final ordinary coverage uses the current-source CPU/device comparison
for drafted, stepped, hollow and sleeve construction.

## Export precision remains a separate boundary

Independent decoding of actual GLB positions and serialized node transforms passes
the original point tolerance, oriented topology and complete represented triangle
multiset checks. Maximum decoded position error across all stages is
**3.725290298461914e-7**, below 2e-6. The exported position streams remain f32.
Exported volume error peaks at **1.2983567728497292e-5** and is retained as a
quantization diagnostic, not passed against the canonical mesh's volume gate.
This uses mathematical f64 node evaluation; it does not certify arbitrary game
engine world-transform arithmetic or analytic surfaces.

## Additional review checks

- [Two-hole non-f32 profile](multiple-holes/summary.json): the unchanged concave
  profile passes on CPU and Metal with identical meshes, volume
  `151.87500000000003` against `151.875`, and Euler characteristic −2.
- [Historical checkpoints](compatibility/summary.json): three retained source,
  changed and returned canopy checkpoints reopen/save byte-for-byte unchanged on
  CPU reference. Compatibility is checked against actual prior files.
- [Duplicate authored-anchor rejection](duplicate-anchor-native/summary.json): an
  identical duplicate JSON key, with the original checksum unchanged, rejects
  before loading and leaves the current document unchanged.
- [Seven-request example](docs/example-final-summary.json) passes on the final
  binary with explicit reference execution.
- Final [strict workspace Clippy](checks/clippy-final-source.log) and
  [formatting](checks/format-final-source.log) pass.

The [ordinary reference control on the initial implementation binary](ordinary-control-initial/summary.json)
reproduces the old combined error `4.143350594176809e-6`, with the other three
controls passing. The [historical ordinary failure](../profile-solid-construction/verification.md)
remains intact. Precise continuation does not change ordinary f32 guards or claim
that the ordinary representation now passes.

## Corrections and retained attempts

Review added explicit seam metadata and local cap UV charts, with rejection when
f32 UVs collapse or reverse. The new two-hole case exposed a triangulator-created
near-collinear ear between a hole and an outer corner. Deterministic ear selection
now prefers the valid ear with greatest minimum altitude, preserving exact input
coordinates and predicates. UV, geometry, topology and precision guards were not
loosened. A dedicated streaming deserializer rejects duplicate authored-anchor IDs;
other existing map parsers were not changed.

The [initial Clippy attempt](attempts/clippy-initial/summary.json) caught a new CLI
test treating string preview tokens as u64; root corrected the test. The
[earlier workspace attempt](attempts/workspace-interrupted/summary.json) and
[initial workflow](attempts/workflow-initial/summary.json) were deliberately stopped
when the triangulation issue was found. They are not final acceptance runs. A
first compatibility probe exceeded its 60-second client wait; the final read-only
probe allowed 900 seconds per response, without changing any geometric bound or
resending a timed-out request.

## Provenance and reproduction

The final executable is pinned by [binary metadata](binary.json):
`00e1531251646d2f11e3d9a6acb6f09d670a2893765978937b0f08fe9267f1dd`.
The executable itself remains under ignored `artifacts/local/`.
[Implementation hashes](source-manifest.json) cover 969 implementation/toolchain
files. The workflow additionally froze 989 code/toolchain/example files and
[verified them afterward](workflow/source-hashes-verified.json), recording the
single intentional `scripts/README.md` navigation change separately. Original
fixture manifests are checked before and after execution. See [baseline metadata](baseline.json).

Run from the repository root with the pinned toolchain and a fresh output path:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_precise_profile_solids.py --mode both \
  --binary target/release/mesh-cli --out artifacts/local/precise-profile-new
```

[Retention metadata](retention.json) maps large raw JSON files to lossless gzip
copies and records their uncompressed hashes. Raw historical paths are evidence,
not portable replay commands. Existing retained artifacts and fixtures were not
modified. No visual review, broad portability, Blender parity or performance claim
is made by this milestone.
