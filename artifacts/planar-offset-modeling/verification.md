# Root review and verification

GPT-6.1 Sol agents implemented owned planar offset geometry, document/API integration
and the frozen armor verifier. Root reviewed the implementations, corrected seam
publication, integrated the layers and ran the Rust and workflow checks.
Optimization remains paused.

## Workflow and independent expectations

The frozen L-shaped armor outline with a rectangular slot authors UV1 and uniform
RGBA before constructing two trim bands. Both named annuli are extruded by .5;
width regenerates from .25 to .375. Independent expected band areas are 8.5 and
12.75, with solid volumes 4.25 and 6.375. Separate controls exercise all three
join styles, a two-component split and disappearance. These use authored polygons,
analytic areas and explicit circular samples, not the engine's offset planner.

Private preview/discard, replay, invalid-parameter atomicity, undo/redo, native
reopening and continued regeneration are checked. Native continuation compares
canonical mesh content because revision-scoped identifiers may change; CPU/Metal
comparisons require exact full stage meshes and final GLB bytes. GLB export follows
native recovery and represents the changed-width solid. No visual review is claimed.

## Checks actually run

Root executed all Cargo and recorded workflow checks using pinned Rust 1.98.1,
Cargo.lock and CARGO_PROFILE_RELEASE_LTO=off. Agents also ran the four focused
Python oracle tests; root's standard runner reran them within the total below.

| Check | Result | Evidence |
| --- | --- | --- |
| Planar offsets, attributed extrusion and existing profile regressions | 19 passed on CPU reference | [model-6](checks/model-6.log) |
| Document wrappers, f64 regeneration, atomicity and native continuation | 3 passed on CPU reference | [document-3](checks/document-3.log) |
| Complete native test module, including new capability guards | 110 passed on CPU reference | [native-1](checks/native-1.log) |
| Joined offsets/bands and existing profile extrusion GPU regressions | 3 passed on actual Apple M5 Pro/Metal | [gpu-2](checks/gpu-2.log) |
| Standard quick | 174 Python tests, formatting, strict workspace/all-target Clippy, release build, explicit reference smoke passed | [summary](quick/summary.json), [Python log](quick/runner.log) |
| Frozen armor workflow and controls | Passed on reference and Metal; exact stage meshes and GLB bytes | [final summary](workflow/summary.json) |

There are **135 distinct focused Rust tests**; earlier/repeated subsets are not added.
Native tests ran before the final seam correction and equivalent lint cleanup;
the final model/document/GPU runs and final workflow cover those subsequent changes.
Strict workspace Clippy gives compilation/lint coverage, not full runtime coverage.

All armor/miter/split expected coordinates have zero error. The sampled-round square
has maximum coordinate error 1.608010977705021e-7 against the unchanged 2e-6 gate.
The baseline solid has V/E/F = 40/60/24, two closed components and measured volume
4.2499999999999964. Width .375 continuation also passes the independent 6.375 volume
gate. Export represents that reopened changed-width solid.

Baseline commit and immutable binary hash are in [provenance](baseline-provenance.json).
Final immutable workflow CLI and quick binary SHA-256:
b52c54dc8dd1872de8141bac95e64a0edbf7bc1b60d9f6743440b518731c4b87.
The workflow also records the driver hash. Exact source hashes are retained in
[source manifest](source-manifest.json); compressed evidence hashes are in files.json.

## Review corrections and retained attempts

- Replaced floating grid ordering/membership with exact rational construction on
  represented source f32 coordinates and authored f64 distances. A predecessor of
  the exact disappearance distance must reject its unrepresentable tiny survivor;
  it cannot silently round into disappearance.
- Corrected nested band hole assignment to the smallest containing positive loop,
  allowing both outer and slot trim annuli. Added source winding checks, generated
  edge/gap-relative conversion audits and explicit finite distance bounds.
  Nonfinite or zero-area contours cannot masquerade as empty results.
- The first frozen workflow needed attributed profile extrusion. The final
  implementation preserves top fields, reverses each bottom ring's fields and
  samples wall endpoints. The original fixture, parameters and guards stayed fixed.
- [model-2.log](checks/model-2.log) records a new test's Rust pattern-syntax error.
  After correction, [model-3.log](checks/model-3.log) caught an actual preservation
  bug: a global seam scan changed the first solid while extruding a second.
  Final seam marking is scoped to the edited extrusion and runs after inherited cap
  metadata. Tests independently check chart discontinuities and exact preservation
  of deliberately authored unrelated seam/crease flags.
- [document-2.log](checks/document-2.log) records two incorrect new test assumptions:
  failed preparation may reserve IDs, and resolving an empty output rejects.
  Final tests compare all published payload state except the monotonic allocator,
  verify unchanged receipts/history, and check stored empty roles plus resolver rejection.
  The f64 rejection cases and production transaction semantics were unchanged.
- [quick-1](quick-1/summary.json) stopped on strict Clippy (argument count and
  collapsible guards). Publication now returns generic component roles; the band
  wrapper adds its band role. No geometry or tolerance changed.
- [workflow-1](workflow-1/summary.json) passed before the scoped seam correction.
  It is retained as superseded evidence, not the final implementation report.
- [Baseline](baseline/summary.json) used the prior immutable CLI on reference only;
  discovery rejected the new operation. No baseline Metal run is claimed.

## Contract and limits

See [the feature guide](../../docs/planar-offset-modeling.md) for exact bounds.
Input is one isolated ordinary CCW XY face at z=0, at most 64 total corners,
with CW holes. Authored distances and miter limits remain f64. Miter, bevel and
sampled-round joins are explicit; arbitrary topology repair is unsupported.
Orthogonal miter regions use square-kernel topology construction. Point contacts
reject. Actual disappearance differs from an unrepresentable surviving feature.

Generated charts use XY UV0/UV1; uniform colors are copied, nonuniform colors and
protected source creases reject. Other components remain unchanged. New components
and holes receive local names; regeneration can change counts and ordering.

The new wire operations require planar_profile_offsets_v1 across current state,
history and request ledgers. Attributed extrude_profile broadens input admission
without a new wire shape/capability: existing field guards still apply and older
engines may reject regeneration of newly accepted inputs. Legacy channel-free
extrusion behavior remains unchanged.

Topology planning and exact arrangements run on CPU. Configured GPU execution
constructs geometry through recipes, followed by CPU publication validation.
No performance benchmark, GPU scaling advantage or complete workspace runtime
suite is claimed. Cargo.lock adds a direct dependency edge to the already pinned
num-traits 0.2.19; no package versions changed.
