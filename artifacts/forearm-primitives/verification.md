# Boundary shape primitives and robot forearm housing verification

Recorded on 2026-10-22 on Apple M5 Pro / Metal, using pinned Rust 1.98.1,
`Cargo.lock`, and `CARGO_PROFILE_RELEASE_LTO=off`. Optimization remained paused.
Sol 6.1 agents implemented the four modeling modules and focused tests. The
orchestrator reviewed the algorithms and integration, added API/document/recovery
coverage, and ran the retained workflow, export validation and viewport review.

The [source manifest](source-manifest.json) fingerprints changed Rust/test sources
and pinned workspace/toolchain manifests built over the recorded baseline commit.
The workflow reports record that pre-commit HEAD plus frozen executable/input hashes.

## Implementation and review

The four operations are `extrude_along_curve`, `offset_edge_chain`,
`custom_profile_bevel`, and `guided_quad_fill`. They are available through typed
model operations, named document selections, parameterized programs and JSONL
discovery. Custom bevels resolve a separate exactly-one-face reference target on
each regeneration. Native capability `boundary_shape_primitives_v1` guards current
programs, history and retained request receipts, including abandoned branches.

Review tightened attached extrusion's sampled tangent conditioning and rechecked
root plane, start-center and initial section residuals against the smallest final
feature. The centroid uses source-relative offsets. Custom bevels now check
uncancelled source/inset/depth operands and generated f64 targets against the
smallest affected cell feature; an exactly representable large-translation
regression isolates that conditioning check from ordinary f32 rounding error.

Agent-run focused reference suites passed 22 geometry tests: attached curve 7,
custom bevel 6, open offsets 5 and guided fill 4. The orchestrator's two focused
document tests passed preview/replay/regeneration/native continuation, geometric
failure rollback and invalid secondary targets. The first broad run caught missing
structured custom-bevel `limits` and `attribute_policy` metadata; those fields
were added. Its failed [check record](checks/summary.json) is retained, rather than
rewritten. The geometry/API CPU–Metal example comparison passed in that attempt.

The workflow driver was also reviewed: prefix snapshots run in fresh sessions with
identical preceding allocator histories, allowing exact source-ID preservation
checks. Regeneration/native continuation compare complete attributed graphs when
allocator IDs legitimately change. A finite huge guided tangent exercises an
actual geometric rejection, separate from parameter and target-count failures.

## Final integration checks

The orchestrator ran `python3 scripts/check.py gpu --out artifacts/forearm-primitives/checks-final`.
The [final check summary](checks-final/summary.json) passes: **981 Rust tests,
zero failures and one existing ignored manual Metal diagnostic**, plus 24 Python
runner tests, strict workspace Clippy and formatting. A final formatting check
also passed after the scalar-helper module was named `program_boundary`.
[Reference smoke](checks-final/reference-smoke/report.json) and
[actual-Metal smoke](checks-final/gpu-smoke/report.json) pass with exact mesh equality.
The focused agent/document tests described above are included in the Rust total,
not additional to it. [Test totals](test-totals.json) are parsed from the retained log.

The [schema/example audit](docs-final/report.json) checks 20 generated schemas,
106 operation contracts and 211 documented JSONL requests. Local documentation
links were rechecked after the final evidence/history updates; the
[final link report](local-links-final.json) records that check. The pinned lockfile
and toolchain were used throughout; the new guides document operation-specific
bounds and the public metadata exposes machine-readable limits and field policy.

## Recorded workflow and exports

The orchestrator ran:

```sh
python3 artifacts/forearm-primitives/verify.py --out artifacts/forearm-primitives/verified-final
```

The [workflow report](verified-final/report.json) passes on explicit CPU reference and
actual Apple M5 Pro / Metal. All 18 complete attributed meshes match exactly:
source/result snapshots for each of four primitives at two parameter settings,
plus the default and regenerated full model. Independent checks cover profile
coordinates and metric charts, retained affine fields, dome samples and tangent
contributions, physical cuff offsets and analytic area, every conduit ring's cubic
center/transport/scale/twist, root reuse, incidence and connectedness.

The [fixture guide](README.md) describes the resulting 93 vertices, 168 edges and
76 logical faces. One polygon has a hole; the hole-adjusted Euler characteristic
is zero. There is one connected oriented surface with a nine-edge cuff opening
and a four-edge conduit outlet. UV0, UV1 and colors are present on all faces.
This is a surface housing without authored wall thickness or enclosed volume.

Private preview, exact receipt replay, stale rejection, parameter regeneration,
four invalid parameter changes, invalid guided geometry, invalid boundary count,
undo/redo, native reopening and attributed-graph continuation all pass. Native
files remain below the 64 MiB load limit. Intersections are empty. The binary,
program and driver hashes stayed frozen during the recorded run; the binary was
`f20d7f04de74b9b3e6ea010abaa6a917ea89fb49b1885d6e7f3bb7244898ab28`.

Both GLBs are byte-identical: 40,216 bytes, 173 triangles and two material
primitives, with positions, normals, UV0, UV1 and colors. SHA-256:
`1444256979c8aa49fb61ba83ff28a98ca3c8802009d45e034532de972c9d62dd`.
Khronos glTF Validator 2.0.0-dev.3.10 reports zero errors, zero warnings and six
informational notices for [reference](verified-final/reference/mesh.glb.validation.json)
and [Metal](verified-final/gpu/mesh.glb.validation.json). The notices concern unused
attributes on untextured materials.

The orchestrator visually reviewed the actual-Metal [viewer](verified-final/gpu/viewer.html),
including the [final wireframe](forearm-final.png), [shaded](forearm-shaded.png) and
[open cuff](forearm-open-cuff.png) views. The stepped rim, dome, partial cuff lip
and attached curved conduit are visible. The viewer is an immutable inspection
snapshot; edits run through the API. This is a modeling acceptance fixture, not
a finished game asset or a new game-engine import test.

An earlier [standalone-build acceptance](verified/report.json) also passed. Cargo's
workspace test build produced a different binary, so the final workflow was rerun
against the exact executable used by that regression run. All corresponding
preliminary/final mesh snapshots are byte-identical; both export pairs also have
the same GLB hash. The shaded and open-cuff images above are from that identical
preliminary mesh; the final wireframe and linked viewer use the final run.

Full protocols are losslessly compressed in 34 gzip files. The
[archive manifest](verified-final/protocol-archives.json) records original/archive hashes
and exact roundtrip checks; uncompressed originals were moved to a fresh ignored
scratch directory. New runs must use a fresh output directory.

## Scope and limits

Attached curve extrusion requires a planar closed boundary root, explicit sampled
cubic spans and a transported frame; it leaves the frontier open. Open-chain
offsets require coplanar incident faces with bounded miters and explicit endpoint
treatment. Custom profiles support connected convex reference-face rims with
orthogonal side/termination planes and monotone authored bands; they are not
general rounded bevel junctions. Guided fill reuses a planar four-sided boundary
with matching opposite counts; its additive tangent controls do not implicitly
match adjacent surface derivatives or remesh arbitrary holes.

See the [curve extrusion](../../docs/attached-curve-extrude.md),
[open offset](../../docs/open-edge-offset.md),
[custom bevel](../../docs/custom-profile-bevel.md) and
[guided fill](../../docs/guided-quad-fill.md) guides for exact precision, topology,
resource, attribute and role contracts. Unsupported inputs reject atomically.

Planning and publication validation remain on CPU; the configured GPU executes
modeling recipes. No performance or scaling claim is made. These four primitives
are outside the retained native Blender comparison fixtures, so this milestone
makes no new Blender parity claim; see [comparison scope](../../docs/blender-comparison.md).
