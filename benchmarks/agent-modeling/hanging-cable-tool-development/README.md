# Hanging cable tool development pair

Both Rust and Blender passed the build and withheld native edit. Final adjudication includes independent native reopen, the measured export comparisons, review of the author scripts and a separate run of the archive validator. This single development pair measures one cable workflow. Both real authors built a game cable between unequal-height mounts, then edited the retained native model for a withheld moved-mount/length specification. The same explicit centerline law, physical tolerances, ring/station topology contract and 300-second stage deadline applied. No materials, UVs, rendering or dressing were required.

| Tool/stage | Supervisor-observed and adjudicated seconds | Artifact-ready seconds | Physical triangles | Profile distance bound (m) |
| --- | ---: | ---: | ---: | ---: |
| Rust initial | 153.634 | 144.254 | 4092 | .0003295342 |
| Rust native edit | 101.792 | 91.120 | 4092 | .0005404426 |
| Blender initial | 81.743 | 66.381 | 6204 | .0001426828 |
| Blender native edit | 73.677 | 51.061 | 6204 | .0002342812 |

All four completed within the supervisor-observed 300-second bound. Totals are 255.426 seconds Rust and 155.420 seconds Blender. These include discovery/modeling/scripts, process startup, save/export/self-checks and observed completion; exclude interstage waiting and independent post-handoff grading/reopen. Final-event timestamps were unavailable, so notification latency is not pinned. Artifact-ready times are separately reported and must not substitute for full end-to-end completion. Original nanosecond starts/finishes, hashes and charged times are retained. Failed/missing/late/numerically invalid stages charge300seconds under the protocol.

## Native and self-check review

Rust retained an actual native three-step parameterized program and generated geometry. Its stage2 script loads the frozen input and changes only end_x, end_y, end_z and ideal_length. Program steps compare exactly; document identity remains b33d326be05d03c08e0d3d9eaf05184b, revision1 becomes2. Independent supervisor reopen reproduces the submitted oriented physical triangle soup. The first author transaction requested segments=64, yielding65 points and exceeding the sweep's64-point limit; its exact request and failed traceback are retained. The successful retry uses63 intervals/64 points. Stage1 has19 requests,1 error,6 CLI processes and3,986,598 response bytes; stage2 has13 requests,0 errors,3 processes and3,668,795 bytes. Counts include discovery and verification, not only successful edits.

Blender retains a real local Mesh with3104 vertices,97 stations and32 corners per station, quad skin and two polygon caps, without modifiers. Stage2 edits the original vertex coordinates in place. Original object and Mesh datablock are retained, polygon topology unchanged; built-in readonly session IDs162/163 agree before/after within the same reopened edit process. Input hash matches the frozen stage1 native and output hash matches the frozen stage2 native. Same-name recreation does not satisfy this identity gate. Independent fresh headless reopen reproduces both submitted exports. This meets native editable-geometry continuity, although its retained custom parameters are metadata rather than an automatically regenerating procedural modifier.

Both authors ran real geometric checks and saved verification evidence before final handoff. Rust's verify.py separately reopens and reexports the saved native, checks exact oriented triangles, ring properties and full profile interval extrema. Blender's executed initial/revision scripts run generic properties.measure plus independent analytic derivative-extremum, cap-normal and length checks, with successful process audits. These checks occur **after native save/publication**, before handoff. The frozen brief asks for verification before final handoff; neither is evidence of a precommit transaction guard. Their numeric claims agree with independent grader results. This review does not certify unrecorded activity or a global self-intersection proof: physical skin checks are explicitly finite.

## Preserved dependency error and fairness limits

The initial Rust worker received an incomplete two-file SDK allowlist: Client.__enter__/__exit__ and supplied open_client import mesh_rust_checks, which was omitted. Original supervisor grading therefore failed with `No module named 'mesh_rust_checks'` before numerical evaluation, charging300seconds. That original grade remains alongside the independent regrade of identical frozen author artifacts. Root restored the generic dependency for the supervisor and supplied it in revision materials; geometry/limits were unchanged, authors were not rerun and clocks were not reset.

The initial author's preserved scripts construct Client directly and use try/finally close, avoiding that context-manager route. No missing-module exception appears in preserved author scripts/logs or traced requests; the observed author failure is the65-point sweep above. We cannot exclude unrecorded pre-request Python actions, because a protocol proxy cannot log an import error before a request. Thus the incomplete initial environment is disclosed even though no recorded author failure used it. Recommended charge for the independently regraded initial result is153.634seconds; original automated failure charge300seconds is also retained. Root owns that final adjudication.

Bulk repository docs, examples and asset recipes were excluded before timers. Generic SDK bindings and API introspection were allowed; Blender received no Rust executable or SDK. Both received equal generic measurement/export helpers. The shared explicit law avoids hidden centerline inference; circular ring and station restrictions are predeclared. Tools may use different tessellations, as occurred here. Only one development pair, known task family, incomplete initial Rust helper route, external completion latency and manual provenance review limit generalization.

## Retained evidence and reproduction

`manual-review.json` records recommendations, exact metrics/counts, source diff and original dependency caveat. `evidence.tar.gz` contains the four submitted native assets and normalized meshes/OBJ, author scripts and answers, failed-attempt input/log, exact Rust request traces, Blender process/audit logs, frozen briefs/specs, generic helper sources, all original grades including failure/regrade and supervisor timing records. It includes no executable tool binaries, bulk documentation, duplicated huge receipts or redundant reopen meshes. Native .blend assets are retained because editable-source evidence requires them. `evidence-manifest.json` hashes every compressed member; `archive-sha256.txt` hashes the archive. Original scratch evidence remains untouched.

Run `python3 verify_evidence.py` anywhere with Python3 standard library to verify every archived hash and repeat all four operation-independent geometry and OBJ comparisons. No original scratch folder or installed tool is needed for those numerical checks. Fresh native reopen requires matching external executables: frozen Rust SHA256 `0644594ddf9de618d8981d47f137fb7e2f7db6e68b9350e751e870a54c536cc6`; installed Blender5.1.1 SHA256 `e0a3ac96cb12a8cc48fe7c6955756d6db9f4bbe3059b843a69e386ba004db44c`. Existing fresh reopen records are retained; this packaging review did not rerun authors or rebuild tools. Harness sources inside the archive retain original absolute provenance paths and require path configuration for a new live trial; the standalone validator uses only archived bytes.

## Follow-up on the Rust interface

Replaying the author's build and revision with a compact `apply` receipt produced
2,416 response bytes for each. The full receipts used 1,107,645 and 1,474,658
bytes. Both modes produced identical meshes after each edit. Replaying the
original build after the revision returned the build receipt and preserved the
revised mesh. [Receipt replay](compact-apply-trace-replay.json)

The author also requested the 212,566-byte full profile description. Compact
discovery now returns all seven cross-section shapes and their typed fields in
5,206 bytes. Following that description reproduced the author's 32-corner
section. These are wire measurements from replay. [Profile replay](compact-profile-shapes.json)
