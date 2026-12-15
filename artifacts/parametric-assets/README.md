# Parametric local assets: recorded acceptance

Shared f64 controls, bounded derived expressions, explicit part-program/translation/
socket bindings and private validated previews are implemented. See the
[API guide](../../docs/parametric-assets.md), [before/after gallery](index.html),
[workflow report](workflow-report.json) and [summary](summary.json).

## Results

- **19 unique focused Rust tests pass:** seven existing document tests, seven new
  parametric document tests, and five CLI tests. Tests use CPU reference or explicit
  failure-injection executors. The initial two CLI fixture rejections are retained;
  their initial placements were corrected to agree with their authored bindings,
  then both tests passed. Geometry/conflict guards were not loosened.
- **One building workflow passes on explicit CPU reference execution.** Thirteen
  independent sources retain their original baseline geometry exactly. A single
  width 5→5.6 / height 3→3.3 edit regenerates five sources and moves three instances.
  Eight source documents retain exact IDs, revisions, meshes and triangulation;
  door geometry and placements stay unchanged.
- The window opening and trim widen together; the cornice follows an actual snap
  to a parameter-bound wall socket. Maximum authored box endpoint error is
  `1.0579824483158973e-7` under the unchanged `1e-5` gate. Closedness, volume and
  opening probes are checked independently of the expression evaluator.
- Preview reports exact affected sources, moved instances and a structured socket
  address without publishing. Cycles and a self-crossing wall profile reject
  without partial changes. Undo/redo and one native reopen followed by the same
  guarded edit preserve the graph, programs, geometry and placements.
- A real pre-feature checkpoint from the earlier creature workflow loads and
  resaves byte-exactly; see [legacy recovery](legacy-recovery-report.json).

Root reviewed the implementation and actual exported triangle renders at a shared
camera/scale. An independent Sol 6.1 review identified lost structured preview
diagnostics, corrected before the final build. Root review also improved socket
addressing and translation/rotation conflict handling. The [render report](render-report.json)
identifies actual GLB hashes. Neutral shading does not establish material/UV quality.

The [evidence archive](evidence.tar.gz) retains test logs, the interrupted initial
build, fixture failure/rerun, exact protocol, native checkpoints and source snapshots;
it excludes compiled binaries. [File hashes](files.json) identify retained files.
Only the listed focused checks ran: no full workspace suite, actual GPU run or
performance measurement. Optimization remains paused. Existing retained evidence
was read without modification.
