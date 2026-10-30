# Precise rounded detailing verification

Optimization is paused. The [paired workflow](summary.json) passes all four cases
on explicit CPU reference and actual Apple M5 Pro / Metal: three independent
simple controls and the same original enclosure source and wall/height/draft
cycle used by earlier precise milestones. Source coordinates, original fixture
manifests, fixed mounting domains and the 2e-6 position/volume gates are unchanged.

| Case | Baseline expected volume | Changed expected volume | Worst canonical volume error | Worst decoded GLB position error |
| --- | ---: | ---: | ---: | ---: |
| rounded-pocket | 397.069108021 | 396.035586139 | 3.979e-13 | 2.905e-7 |
| rounded-through | 384.399955749 | 384.197702164 | 1.705e-13 | 2.865e-7 |
| rounded-pad | 402.912190969 | 403.918788861 | 5.684e-13 | 2.947e-7 |
| enclosure | 134.837803534 | 171.731681628 | 5.116e-13 | 3.747e-7 |

The enclosure adds a capsule connector, rounded recessed panel, integrated bosses
with rounded tops and concave feet, and a segmented outer lip. Two-to-three
corner/normal-section sample edits return to two at baseline restoration; all
rounded parameters are explicit in each retained stage. Boss targets remain
`floor.triangle_30` (outer corners 5/0 and hole corner 0) and `floor.triangle_3`
(outer corners 1/2/3). Separate source-only previews independently verify those
same normalized corner domains at both original parameter sets. The capsule
radius is half the actual authored f64 short edge, `0.07499999999999996`, rather
than a rounded nominal `0.075` that would exceed that edge's bound.

All 24 stages pass independent sampled-coordinate, cross-section volume,
oriented closed-edge, connected-vertex-fan, Euler, field and named-output checks.
Consecutive rounded rings have parallel matching chords, so their piecewise
quadratic area integral is exact for the represented planar strips. The oracle
is calibrated against independently closed strip/triangle-fan meshes; it does
not substitute an ideal smooth volume. Worst canonical volume/position errors
are 5.684341886080801e-13 and 7.993605777301127e-15. CPU and Metal agree exactly
on meshes/IDs, attributes, roles, immutable sources, GLB bytes and normalized
requests. Returning parameters restores exact canonical geometry/fields/roles
with fresh generated identities.

Decoded GLB triangle connectivity/winding and the original f32 position gate
pass, with worst position error 3.747381942531547e-7. Exported f32 volume remains
**diagnostic**: its worst error is 7.190666138967572e-6, above the canonical
2e-6 volume gate. That export result is preserved and does not count as canonical
volume fidelity. Source geometry and authored f64 arithmetic are not retargeted.

Successful changed-stage prepare/commit, private preview/discard, replay,
geometry-specific invalid apply/prepare diagnostics, distinct-feature batch
rollback, changed-state native reopening, undo/redo and continued return edits
pass. Every stage checkpoint remains within 67,108,864 bytes; the largest is
54,324,815 bytes. Returned native states reopen and save byte-identically on both
executors. History and the 64 MiB bound are unchanged.

[Focused coverage](checks/coverage-summary.json) passes 16 Rust tests (eight model,
five document, one CLI and two GPU-crate checks), 374 Python tests, strict release
workspace/all-target Clippy, and ten byte-exact old precise checkpoint reopenings.
The [nine-request reference example](example-report.json) passes. The complete
[workspace regression](checks/workspace-tests-complete.log) passes 2,344 tests
across 452 groups, with six existing manual diagnostics ignored and successful
doc-test groups for six crates. Its [terminal result](checks/workspace-tests-complete.json)
is exit 0; the [final coverage summary](checks/final-coverage-summary.json) records
the exact command and counts. The 16 focused tests are part of that workspace
total, rather than additional tests.
Topology planning, native/geometry validation and inspection remain CPU work;
configured GPU recipes construct positions before publication validation.

The coordinating agent reviewed the [decoded full views](viewers/enclosure-preview.png)
and [fixed-scale closeups](viewers/rounded-detail-closeups.png), seeing capsule
ends, rounded recess, boss top and concave foot. The self-contained [baseline](baseline-viewer.html)
and [changed](changed-viewer.html) viewers embed decoded actual-GPU GLB triangles.
[Visual provenance](viewers/provenance.json) binds GLBs, authored camera inputs,
renderers and images. Cleaning unused automatic-scale assignments from the
closeup renderer produces a byte-identical fresh render; baseline/changed use
the same physical scale. Display colors are illustrative. Browser interaction
and material/UV appearance acceptance are unexecuted.

Detail corners are bounded welded concentric sampled patches. Sharp polygonal
rim corners use miter joins and have no spherical-patch role; this is not a
general rolling-ball or curved-face Boolean system. Earlier ordinary-f32 volume
and original-panel/Y surface-fidelity gaps remain open. No optimization,
performance or cross-backend portability claim is made.

The [diagnostic reference preflight](attempts/reference-preflight.json) passed
its enclosure geometry/recovery assertions, including the returned checkpoint,
then failed its final executable/source hash guard as expected: the authorized
diagnostic began before the final binary rebuild and verifier/docs corrections.
It is diagnostic only and supplies no acceptance credit. Original stage reports,
requests and checkpoints remain in the archive. The earlier example report
writer's revision-field nesting error was corrected by processing the same nine
passing retained responses, without rerunning the example; its report records
that correction. Interrupted broad-check compilation attempts are scheduling
events, not passing suites or test failures. Complete current workspace coverage
comes from the single terminal exit-0 run linked above.

[Runtime metadata](metadata.json) pins Git base
`09947d072539ae28062d76c739334196a90a13ff`, executable SHA-256
`2616d6b24b39ed971f5fa7edb7bbb7679983615bd7118a7c87c93e58e78a28fa`,
1,361 source hashes and original fixture manifests. All were checked before/after
the final run and [independently audited](checks/root-runtime-audit.json).
The [source overlay manifest](source-overlay-manifest.json) binds the tracked
patch and six untracked files captured at launch. Extract `final/source-overlay/`,
apply `tracked.patch` to the recorded Git base, then copy `untracked/` over the
checkout to reconstruct the tested source. The [post-run audit](checks/post-run-source-audit.json)
checks later acceptance Markdown changes separately; Rust/Python/examples/config and the executable remain
unchanged. No executable copy is retained.

The [lossless workflow archive](workflow-evidence.tar.gz) is 12,717,342 bytes with
181 indexed members, including complete final/preflight/example requests,
response hashes, all baseline/changed/returned native checkpoints, GLBs, explicit
authored parameters and source overlay. Compact protocols preserve every request
and SHA-256 of every response. Every archive member passed independent streaming
SHA-256 readback; see [archive index](archive-index.json) and the coordinating
agent's [independent archive audit](checks/root-archive-audit.json), which streams
all 390,901,542 logical bytes. The separate [check archive](check-evidence.tar.gz)
retains 56 check-directory files captured after workspace completion, including terminal broad coverage,
earlier scheduling attempts and visual-review inputs. It is 236,417 bytes; every
member passed streaming SHA-256 readback against the original file. See its
[check archive index](check-archive-index.json) and the coordinating agent's
[final independent audit](checks/root-final-audit.json). The main workflow archive was
not rebuilt after native-file pruning.
The later [final format/diff check](checks/final-format-diff-check.json) passes
and is retained separately; the sealed check archive is unchanged.

After independently comparing each archived member and current file with the
[proposed prune manifest](checks/prune-manifest.json), the coordinating agent
removed exactly 25 redundant task-local native files: 333,831,447 logical bytes
(333,873,152 allocated bytes before unlink). The [cleanup audit](checks/root-prune-audit.json)
records that action. Final GPU enclosure baseline/changed native checkpoints,
every usable GLB/viewer/small report and all non-native files remain available.
The verified archive retains all deleted bytes; its bytes, SHA-256 and member
index are unchanged. Prior retained evidence and active workspace checks were
outside the cleanup scope.

Extract into a fresh ignored directory:

```sh
mkdir artifacts/local/my-rounded-evidence
tar -xzf artifacts/precise-rounded-detailing/workflow-evidence.tar.gz -C artifacts/local/my-rounded-evidence
```

The optional NumPy/Pillow preview renderers require explicit inputs and a fresh
output; these packages are not modeling acceptance dependencies:

```sh
python3 artifacts/precise-rounded-detailing/viewers/render_export_preview.py --glb-dir artifacts/local/my-rounded-evidence/final/gpu/enclosure --out artifacts/local/my-rounded-evidence/fullview.png
python3 artifacts/precise-rounded-detailing/viewers/render_rounded_closeups.py --glb-dir artifacts/local/my-rounded-evidence/final/gpu/enclosure --out artifacts/local/my-rounded-evidence/closeups.png
```

For a new run, preserve this evidence and use a new directory:

```sh
python3 scripts/verify_precise_rounded_detailing.py --mode both --out artifacts/local/my-rounded-details
```
