# Local parts: recorded implementation and acceptance

Independent ordinary part documents, reusable rigid instances, atomic asset edits,
part-scoped discovery/inspection and one native asset checkpoint are implemented.
See the [API guide](../../docs/local-parts.md), [gallery](index.html) and
[exact summary](summary.json). Optimization remains paused.

- **14 unique focused Rust tests pass:** 4 model, 7 document, 3 CLI. The initial
  compile/assertion failures and corrected reruns are retained. Test assertions
  were corrected for normalized programs and nested error sources; engine behavior
  was not changed to bypass either failure.
- **Creature:** explicit CPU reference and Apple M5 Pro / Metal pass. Final local
  head/eye meshes and GLB bytes match exactly. Two sources serve three instances;
  head edits leave the eye document unchanged. Native reopening and repeating the
  same edit are exact. See [GPU report](organic-report.json) and
  [paired comparison](reference-metal-comparison.json).
- **Building:** thirteen local sources and thirteen instances pass authored
  dimensions, openings, closedness, isolated wall-height editing, export and native
  reopening. Twelve unrelated sources stay unchanged. See [report](building-report.json).
  **The old-artifact comparison remains failed:** maximum difference is
  `1.043081283569336e-5` against the unchanged `1e-5` gate. Old staged window rails
  already missed their authored X endpoints by `1.0375976562393419e-5`;
  new authored endpoint error across all boxes is at most `1.0579824438750052e-7`.
  [Coordinate diagnostic](building-coordinate-diagnostic.json) records old/new/authored
  values. Explicit diagnostic continuation reports a comparison-difference status,
  never a full pass; no fixture, geometry guard or tolerance was relaxed.

Root inspected the actual exported geometry renders: taller door/window module
and final Metal creature. These neutral shaded views establish neither finished
materials nor production appearance. [Render report](render-report.json) records
source GLB hashes and view directions. Interactive viewers retain physical triangles.

The [evidence archive](evidence.tar.gz) contains protocols, native checkpoints,
initial failures, focused test logs, fixtures and final source snapshots. It omits
compiled binaries. Initial and final source hashes distinguish the later test and
reporting corrections. [File hashes](files.json) identify retained outputs.
No full workspace suite or performance run was performed; GPU coverage is the
organic workflow only. Assembly/export/recovery are CPU utilities.
