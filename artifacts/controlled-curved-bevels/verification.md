# Controlled curved bevel verification

This milestone adds `bevel_quad_chain_controlled` and `bevel_quad_corner` through
Rust operations, named selections, Scalar programs, JSONL discovery and native
capability `controlled_curved_bevels_v1`. The Sol 6.1 agents implemented geometry,
API integration and focused checks; the root agent reviewed the changes and ran
the combined workflows, exports and workspace acceptance. Optimization is paused.

## Workflow evidence

The [driver](../../scripts/verify_controlled_bevels.py) ran against the final release
binary on the explicit CPU reference executor and **Apple M5 Pro / Metal**. The
GPU executor performs WGSL recipe construction with CPU logical planning and
publication validation; there is no reference fallback. This is modeling
acceptance, with no performance or scaling claim.

- [Machine-readable summary](workflow-summary.json).
- [Reference report](reference/report.json) and [GPU report](gpu/report.json).
- [GPU viewer](gpu/viewer.html), [GLB](gpu/model.glb), [mesh](gpu/mesh.json) and
  [continued native checkpoint](gpu/continued.native.json.gz).
- [Cage](gpu/stages/cage.html), [closed shell](gpu/stages/shell.html) and
  [subdivision](gpu/stages/subdivision.html) snapshots.
- [Patch](gpu/corner/patch.html) and [miter](gpu/corner/miter.html) corner snapshots.
- Complete [reference protocol](reference/protocol.json.gz) and
  [GPU protocol](gpu/protocol.json.gz), with additional stage/corner protocols
  beside their respective artifacts. Native and protocol files are gzip-compressed
  without changing their JSON bytes.

| Shoulder stage | Vertices | Edges | Logical faces | Boundary edges |
| --- | ---: | ---: | ---: | ---: |
| Bent source | 8 | 10 | 3 quads | 8 |
| Surface inset | 16 | 26 | 11 quads | 8 |
| Variable bevel with quad transitions | 20 | 34 | 15 quads | 8 |
| Thickness | 40 | 76 | 38 quads | 0 |
| One subdivision | 154 | 304 | 152 quads | 0 |

The shoulder is one connected, consistently oriented closed shell with Euler
characteristic 2. Its baseline subdivided signed volume is
**0.3409523267623718**; regeneration changes it to **0.3796902109988709** while
retaining topology. Native continuation restores baseline geometry and connectivity.

Independent checks verify two cylindrical inset positions, smooth-step physical
rail setbacks (maximum error **1.12e-8**) and all 20 front/back vertex-normal
thickness pairs (maximum coordinate error **5.68e-8**). Face-boundary incidence
matches the stored edge pairs, all internal edge uses oppose, faces have positive
triangle area, and both shell stages have positive signed volume. The engine's
original-target and represented geometry/contact checks also remain enabled.

Private preview leaves the document empty until commit. The committed request
replays without applying twice. Width, arc length, depth and thickness regenerate
through semantic queries and named outputs. A late invalid bevel leaves published
content, revision and history unchanged; only the monotone ID allocator may
advance. Undo/redo and native continuation are checked.

The separate bent four-quad corner switches between a 16-face patch (six quads,
ten triangles) and a 12-face miter (four quads, eight triangles), each preserving
a single oriented disk and its eight-edge outside boundary. Patch width also
regenerates. The empty miter `junction` role produces the standard empty-selection
resolve diagnostic; its `bevel` continuation remains available.

**Seven mesh pairs match exactly** between reference and Metal: final shoulder,
cage, shell, subdivision, patch, regenerated patch and miter. **Seven GLB pairs are
byte-identical**. All **14 exports pass Khronos glTF Validator 2.0.0-dev.3.10 with
zero errors and zero warnings**; each has two informational unused-field messages.
Validation reports are stored beside each GLB. Native browser review inspected
the cage, subdivided shell and corner patch; [shell](gpu/preview.png) and
[corner](gpu/corner/preview.png) captures retain the inspected views.

## Review and limits

Review fixed shoulder UV chart ownership at corner junctions and the patch's
side displacement, with regressions for distinct face charts, independent
positions/areas, outside geometry, policies and collision rejection. The fixed
half-weight patch lens still rejects unsupported folds and intersections. Source
budgets precede source scans, and distance stations require a unique source-vertex
match. The original chain-bevel API and output behavior remain intact.

The controlled collar uses existing source stations only. Capped ends require
source-boundary attachments; quad transitions and caps require three profile
samples. The corner is exactly two adjacent one-edge arms in a complete four-quad
star, not a solver for longer chains or arbitrary bevel networks. Consult the
[feature guide](../../docs/controlled-curved-bevels.md) for the full contracts.

The closed shoulder uses a coarser three-span source and larger details than the
[older open-surface study](../curved-modeling/verification.md), and applies
thickness before subdivision. It does not change that study's recorded thin-shell
precision rejection. Existing precision/contact bounds remain unchanged. The
coarse cage and concentrated end transitions are visible after one subdivision;
this fixture establishes a bounded modeling workflow, not automatic production
asset quality or smooth-limit surface preservation. No new Blender comparison,
Godot import or cross-backend portability result is claimed.

## Reproduction and checks

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_controlled_bevels.py --out artifacts/local/my-controlled-bevel-workflow
python3 scripts/check.py gpu --out artifacts/local/my-controlled-bevel-gate
```

Use fresh output directories. Recorded workflow invocation:
`artifacts/local/controlled-bevel-workflow-3`; release binary SHA-256:
`f2e3a338b166d9e80707c45d076ee8c9729ec876857f7ea1103c2b14b45c4c08`.
Pinned toolchain: Rust 1.98.1; committed Cargo.lock; verification builds used
`CARGO_PROFILE_RELEASE_LTO=off` without changing Cargo profiles.

Focused checks passed: 7 controlled model tests plus 8 legacy chain tests on the
reference evaluator, 5 corner model tests on the reference evaluator, 121 document
library tests with reference test executors, and 3 actual Metal GPU integration
tests with independent geometry/attribute assertions. Strict workspace Clippy and
formatting passed. The workflow and export checks above were run by the root agent.

The final [workspace gate](check/summary.json) passed **1,521 Rust tests,
zero failures and 1 existing ignored manual diagnostic**, plus **31 Python
checks**, strict workspace Clippy, formatting and both reference and actual Metal
protocol smokes. The smoke meshes match exactly. The gate's binary hash matches
the retained workflow hash above. The root agent executed this complete gate.
[Workspace log](check/tests.log) · [Clippy log](check/clippy.log).

All changed Markdown links and both runnable JSONL examples were checked.
No optimization code or Cargo profile changes were introduced.
