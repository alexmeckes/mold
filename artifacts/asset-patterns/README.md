# Local asset patterns: recorded acceptance

Linear/grid/radial part-instance patterns, pivoted rotations, count-change previews
and scoped clearance inspection are implemented. See the [API guide](../../docs/asset-patterns.md),
[gallery](index.html), [workflow report](workflow-report.json) and [summary](summary.json).

## Results

- **33 unique focused Rust tests pass:** 3 CLI pattern, 5 CLI local-part, 5 document
  pattern, 7 document local-part, 7 document parameter, 2 frame-math and 4 assembly
  tests. The first run stopped at a native diagnostic regression; root restored
  the required/supplied capability names and the exact test passed its rerun.
  The failed log is preserved. Existing acceptance and geometry guards are unchanged.
- **One CPU reference vent workflow passes on its first attempt.** Width changes
  1.4→1.8, louver count 5→7 and tilt 0.2→0.45 radians in one atomic edit. Six source
  documents serve 13→15 instances; every louver node shares one exported mesh.
  Exported source positions match source meshes exactly. Maximum world-corner
  error is below `2.94e-8`, under the unchanged `1e-5` bound.
- Preview reports new members and count-reduction removals without mutation.
  Source documents for the left/right housing and mounting tabs remain exact;
  fixed mounting placements stay exact. Undo/redo and one native reopen followed
  by the same edit preserve definitions, membership, sources and placements.
- Two selected clearance pairs pass per state. Adjacent-louver gaps are about
  0.16448 and 0.10556 against a 0.07 requirement. Louver/frame gap is about 0.02
  against 0.01; requesting 0.03 correctly returns a failed clearance result from
  a successful read-only query. This is not an all-pairs or swept-motion certificate.
- A real earlier parameterized-building checkpoint loads and resaves byte-exactly;
  see [legacy recovery](legacy-recovery-report.json).

Root inspected actual exported geometry at one shared camera/scale. Detached
mounting tabs remain at their authored fixed positions; this fixture is not a
finished mounting assembly. Neutral shading does not establish material/UV quality.
[Render metadata](render-report.json) records view settings and export hashes.

The [evidence archive](evidence.tar.gz) retains protocols, native files, focused
logs, diagnostic correction and source snapshots, excluding compiled binaries.
[File hashes](files.json) identify retained outputs. New grid/radial and standalone
rotation cases are covered by focused Rust tests; the single visual workflow uses
a linear louver pattern. No actual GPU/full-workspace/performance suite ran.
Optimization remains paused; prior retained evidence was not modified.
