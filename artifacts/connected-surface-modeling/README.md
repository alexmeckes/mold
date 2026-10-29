# Connected surface modeling: partial workflow acceptance

**The three new primitives pass; the finished thick canopy does not.** Quad
rail/open-section output, variable open-section sweeps and attached open-chain
lofts are implemented through Rust, document/program APIs and JSONL discovery.
Optimization remains paused. See [the feature guide](../../docs/connected-surface-modeling.md).

## Accepted primitive scope

The [final primitive-only summary](primitive-workflow/summary.json) passes baseline
and edited controls on explicit CPU reference and actual Apple M5 Pro / Metal.
Meshes, IDs, assemblies and GLB bytes agree exactly. The connected roof, fascia
and lip remain welded in the source mesh; the viewer splits their face groups
for presentation. The gutter changes section along its named path. No roof
thickness or finished-shell acceptance is implied by this separate run.

[Baseline viewer](primitive-workflow/gpu/baseline/full-viewer.html) ·
[Edited viewer](primitive-workflow/gpu/changed/full-viewer.html)

The original [finished-canopy fixture](../../docs/examples/connected-surfaces/program.json)
and its dimensions, coordinates and tolerances remain unchanged. The separately
scoped [primitive verifier](../../scripts/verify_connected_surface_primitives.py)
omits the shell step, adjusts the roof's count-checked staging selection to the
existing surface, and separates face groups for assembly viewing. This is an
explicit subset of the requested workflow, not a replacement acceptance gate.

| Independent primitive check | Result |
| --- | --- |
| Every vertex, maximum coordinate error | 1.0656095845718028e-6, fixed bound 2e-5 |
| Surface area | Maximum error 1.7209692042552405e-6, fixed bound 2e-4 |
| Unrelated closed component volume | Error 7.152557407463789e-9, fixed bound 2e-5 |
| Connected roof/fascia/lip before shell | 35 vertices, 58 edges, 24 quads; one component |
| Shared attachment boundaries | Eight retained edges have exactly two owners |
| Variable gutter | 20 vertices, 31 edges, 12 quads; one boundary loop |
| Source preservation at attachment | Original vertices, edges, faces and present attributes remain exact |
| Negative controls | 0.01 displacements and assembly-frame changes reject |

Attachment mutation checks are retained for [CPU](connected-surfaces-reference-2/reference-attachment/report.json)
and [Metal](connected-surfaces-gpu-2/gpu-attachment/report.json). They build the
source, bake its program, then apply the loft to named edge selections without
reallocating the original geometry. Focused model tests additionally exercise
populated UV1/colors and seam/crease preservation.

The primitive-only workflow passes private preview/commit, idempotent replay,
recipe replacement with changed controls, live undo/redo, current-state native
reopening and GLB export. Current-state saves intentionally retire old replay
and omit undo history in the saved copy. GPU integration tests separately exercise
`SetParameters`. One unrelated component retains exact geometry and attributes.
[Frozen metadata](primitive-workflow/run-metadata.json) and the independent
[post-run audit](primitive-workflow/post-run-hash-audit.json) verify **967 source
hashes** and the final release executable hash.

## Finished-canopy rejection retained

The [CPU run](connected-surfaces-reference-2/summary.json) and
[Metal run](connected-surfaces-gpu-2/summary.json) reject the baseline shell at
thickness 0.1 during CPU planning, before publication. Separate diagnostics also
attempt both baseline and changed thickness 0.12, before and after staging:
[CPU diagnostics](connected-surfaces-reference-2/reference-shell-diagnostic/report.json),
[Metal diagnostics](connected-surfaces-gpu-2/gpu-shell-diagnostic/report.json).
All four cases per executor reject before the staging operation can execute;
the document remains empty after each rejected transaction.

The existing shell planner cannot represent these generated coordinates within
its unchanged dimension-relative f32 error bound:

| Control | Closest f32 Y-coordinate error | Allowed error |
| --- | --- | --- |
| Baseline, thickness 0.1 | 2.0021359059541055e-7 | 2.0000000298023224e-7 |
| Edited, thickness 0.12 | 1.3491597083969964e-7 | 1.155799453074431e-7 |

The [numerical audit](checks/shell-rejection-audit.json) retains original targets,
nearest f32 coordinates and bounds. Choosing another f32 value cannot reduce
these nearest-representable errors. No tolerance was widened and no authored
point or thickness was rounded to clear the failure.

The earlier [synthetic calibration](development/connected-surfaces-synthetic-1/report.json)
also predicts a changed post-staging thickness residual of 9.92074454e-7 against
8e-7. That is a separate hypothetical failure: actual shell construction already
rejects before staging. A focused U-section test retains its original 0.1 shell
rejection alongside a distinctly authored 0.25 accepted control. That control
does not clear either canopy rejection. Extending precision support is separate
future work; this milestone makes no finished-roof, structural or collision claim.

## Verification and compatibility

[The scope manifest](checks/scopes.json) records **191 focused Rust tests**:
17 model, 13 document, 136 native persistence/capability, 21 CLI, one semantic
schema, one preallocation-bound test and two GPU-crate tests. The latter comprise
one explicit reference test and one actual Metal test with **31 GPU recipe
dispatches**. [Quick integration](checks/quick/summary.json) passes formatting,
**332 Python tests**, strict workspace/all-target Clippy, the release CLI build
and reference protocol smoke. Release checks use `CARGO_PROFILE_RELEASE_LTO=off`;
repository profiles remain unchanged.

[Legacy compatibility](checks/legacy/report.json) reopens both retained checkpoints
from the previous milestone with exact meshes and IDs. Fresh execution of both
old triangle recipes also reproduces their original geometry, IDs and attributes.
Omitted topology still serializes without the new default field. Capability tests
cover direct operations, selection wrappers, program/body definitions, history,
request ledgers and abandoned requests; old triangle use does not require the new
quad capability.

The full workspace runtime suite was not rerun. [Visual review](checks/visual-review.json)
was unavailable because local browser use is disabled in Work settings. No visual
acceptance or performance improvement is claimed. CPU code plans and validates;
the configured GPU executor constructs recipes without silent fallback.

## Review and developmental evidence

Review added original-guide underflow rejection and bounded program guide arrays
before scalar evaluation/copying. It also fixed direct-operation capability
detection through the actual `parameters.params` wrapper. Initial native tests
caught a mistaken wrapper in their own fixture and an integer-versus-float JSON
comparison; corrected tests verify omitted defaults and typed round trips.
Earlier failed [native checks](development/native.log),
[follow-up checks](development/native-final.log) and the initial
[integration failure](development/quick-1/summary.json) are retained separately
from final verification. The latter caught a missing test-only `Clone` and a
Clippy warning, both corrected.

The first native canopy attempts ([CPU](development/connected-surfaces-reference-1/summary.json),
[Metal](development/connected-surfaces-gpu-1/summary.json)) rejected a face-only
vertex projection applied to an edge target. Using the existing named vertex
role corrected the client request without changing its intended target vertices.
The retained failed finished-canopy runs then reached the actual shell precision
guard. An earlier successful primitive-only run is under
`development/connected-surface-primitives-1`; final claims use `primitive-workflow`.

[sha256.json](sha256.json) covers every retained file except the manifest itself.
