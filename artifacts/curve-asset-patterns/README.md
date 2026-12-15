# Curve-following asset patterns: recorded acceptance

Named open curve/path resources now drive reusable rigid part instances with
count or spacing, end margins, fixed-up or transported frames, and roll. See the
[API guide](../../docs/curve-asset-patterns.md), [gallery](index.html),
[workflow report](workflow-report.json) and [summary](summary.json).

## Results

- **39 unique focused Rust tests pass:** 11 CLI, 23 document and 5 model tests,
  including 10 new path-pattern tests. The initial missing-capability test failed
  because its checksum helper did not reproduce typed f32 serialization. The
  test-only correction also requires the expected semantic tamper error. Engine
  code and the compiled CLI are unchanged. Initial and corrected logs are retained.
- The CPU reference curved-railing workflow passes all 75 requests in its corrected
  run. One atomic edit changes bend 0.5→1.0 and spacing 0.8→0.6 m, producing
  five→seven posts. The rail regenerates; the post mesh, IDs, attributes, document
  identity and source revision remain exact. All post GLB nodes reuse one mesh.
- Independent cubic sampling and polyline arithmetic check every station and
  frame; independent source/world corner and volume checks pass. Maximum station
  error is `1.29e-15` under `1e-12`; maximum source/world coordinate error is
  `2.124e-7` under `1e-5`; maximum volume error is `4.127e-8` under `1e-6`.
  Exported source positions match the source meshes exactly.
- Selected adjacent-post clearances are about 0.723362 and 0.523342 m against a
  0.45 m requirement. The selected post/rail clearance is about 0.05 m in both
  states against 0.04 m. Only those two pairs per state are checked.
- Private preview reports changed placements and added members without changing
  published state. One undo/redo and one native reopen followed by the same edit
  preserve sources, definitions and placements exactly.
- A real earlier linear-pattern checkpoint loads and resaves byte-exactly; see
  [legacy recovery](legacy-recovery-report.json). The guide's complete three-request
  JSONL example also passes on explicit CPU reference.

The initial workflow attempt failed a redundant bit-exact upright-axis assertion:
authored constant-Z cubic evaluation differs in the last f64 bits, producing an
up-axis error of at most `2.539e-15`. The corrected driver applies the original
`1e-5` frame gate and reports the measured error. Source coordinates, fixture,
binary and all frozen numeric gates are unchanged. The failed report and both
driver versions remain in the evidence archive.

Root inspected the actual exported geometry in both states at one shared camera
and scale; [render metadata](render-report.json) records settings and GLB hashes.
The intentional 0.05 m post/rail gap remains visible. This is an independent-part
modeling fixture, not a joined or finished railing. Neutral shading does not
establish material or UV appearance.

The [evidence archive](evidence.tar.gz) retains protocols, native checkpoints,
focused test logs, source snapshots and verification corrections, excluding
compiled binaries. [File hashes](files.json) identify retained outputs. The
visual workflow uses one planar sampled path and zero roll; other supported
frames and count distributions are exercised by focused tests. Distances are
sampled chords, not analytic arclength. No all-pairs or swept-motion clearance,
actual GPU, full-workspace or performance result is claimed. Optimization remains
paused; prior retained evidence was not modified.
