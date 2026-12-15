# Practical asset modeling review — 2026-10-31

[Open the review gallery](index.html) for actual exported triangle renders and
the building/head orbit viewers. All asset trials used the existing explicit CPU
reference CLI, SHA-256
`3357242996e3c23830e4626fed743c9f2aa375cdc688a07c21c2cfcd483cd205`.

| Brief | Outcome |
| --- | --- |
| 120 × 80 × 35 vented housing | Seven precise features, closed one-component mesh, exact outer bounds, independent feature-coordinate witnesses and exact native reopening pass. Original GLB world-error gate fails: `3.659239781470162e-6 > 2e-6`. The review GLB uses a separately declared `1e-5` tolerance and does not establish original export acceptance. |
| 5 × 0.24 × 3 door/window module | Thirteen assembly parts; wall dimensions/volume, apertures, door recess, sill placement and 3 → 3.3 height edit pass. Reopening and reapplying the edit reproduces the taller source mesh exactly. |
| Small creature head | Loft, sculpt and volume relaxation pass, including 32 fixed vertices, symmetric geometry and approximately 0.175 muzzle displacement. Two eye instances complete the visual assembly; source/native/assembly recovery passes. Same-mesh eye insertion remains rejected. |

The shared modeling blocker was intentional intersection between separate parts
in a mesh document. Two trials completed via existing assemblies, preserving final
dimensions and placements. The API change explains that route in intersection
diagnostics; focused discovery now exposes the existing `profile` and
`game_surface` program actions. No geometry algorithm, tolerance or validation
guard changed. Nearby source staging was necessary for the organic eye's ordinary
precision contract; assembly does not remove that authoring limitation.

Sol 6.1 agents executed the trials and changes. Root reviewed the implementations,
trial checks and three actual-export renders; a separate agent reviewed both API
fixes. The images use neutral flat shading and are visual inspection aids, not
material or UV acceptance. The head is a simple blockout, not a finished character.

[Summary and final check results](summary.json) distinguish original trial binary
evidence from the rebuilt API checks. [Compressed evidence](evidence.tar.gz)
preserves attempts, errors, requests/responses, native checkpoints, programs,
assembly manifests, source snapshots and logs under their original repository
paths. Its SHA-256 is in the summary. No compiled binaries are archived.

The detailed [trial guide](../../docs/asset-modeling-trials.md) links frozen briefs,
repeatable drivers and the rejection ledgers. Failed client requests and harness
corrections are recorded separately from geometric rejection. These three bounded
briefs do not measure general agent success or establish production modeling
parity. No GPU, full-workspace, performance or external-engine import checks were
run in this pass. Optimization remains paused.
