# Closed-loop asset patterns: recorded acceptance

Closed patterns distribute independent reusable parts around named closed cubics,
with count or explicit spacing policy, physical offset and inspectable seam frames.
See the [API guide](../../docs/closed-asset-patterns.md), [gallery](index.html),
[workflow report](workflow-report.json) and [summary](summary.json).

## Results

- **65 focused Rust tests pass**: 17 CLI, 35 document and 13 model tests,
  including 13 new closed-loop tests. Coverage includes cyclic station arithmetic,
  nonplanar transported-frame residual and correction, exact-spacing rejection,
  invalid sources, atomic previews, resource bounds and native semantic tampering.
- **One first-attempt CPU reference hatch workflow passes 82 requests.**
  One atomic edit changes width 2.4→3.0, height 1.6→2.0, clip count 8→12 and
  physical start offset 0.10→0.25. Plate and seal regenerate; the reusable clip's
  mesh, IDs, attributes, document identity and part revision stay exact.
- Independent cubic samples, incoming chord tangents, oriented box corners,
  annular seal volume and filled 32-gon plate volume check both states. All cyclic
  station gaps, including last-to-first, match the authored layout. Frozen gates
  are 1e-5 for coordinates/frames/clearance, 1e-12 for stations/distances and 1e-6
  for volume; [exact errors](summary.json) are retained.
- Last/first clip distances are approximately 0.59913 and 0.49524, above the 0.45
  requirement. The selected clip/seal distance is approximately 0.05 in both
  states, above 0.04. These selected static checks are not all-pairs or motion
  collision certification.
- Each GLB contains three source meshes; all clips share one export mesh.
  Private preview, one undo/redo and one baseline-native reopen followed by the
  same edit recover exact source meshes and placements.
- An actual earlier surface-attachment checkpoint loads/resaves byte-exactly;
  [legacy recovery](legacy-recovery-report.json) records the source and hash.
  The guide's complete three-request example passes on CPU reference.

Root review found and fixed a represented-arithmetic edge case before the build:
a wrapped station could round to the excluded endpoint. The implementation now
rejects nonfinite, duplicate or out-of-domain wrapped stations without adjusting
controls. Its deterministic regression is included. All focused tests and the
workflow passed on their first executed attempts. Source stayed frozen during
build and execution.

Root reviewed actual exported GLB geometry at a shared camera and scale.
[Render metadata](render-report.json) records settings and export hashes.
The fixture has a filled faceted plate, separate swept seal and deliberately
separated box clips. It demonstrates editable distribution, not finished hardware,
a welded assembly or mechanical retention. Neutral renders do not establish
material or UV quality.

The [compressed evidence](evidence.tar.gz) retains focused-test logs, protocol
logs, native checkpoints, source snapshots/hashes and independent preflight.
No compiled binaries are retained. [File hashes](files.json) identify outputs.
The workflow uses planar count distribution and fixed-up frames; nonplanar
transported closure and spacing policies are covered by focused tests.
Distances follow sampled chords, and frame closure does not smooth tangent corners.
No actual GPU, full-workspace or performance suite ran. Optimization stays paused.
