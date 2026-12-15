# Post-v7 disclosed development result

The fixed three-case comparison missed its continuation threshold. Both tools
accepted four of six stages under the frozen checks. The kernel won one pair.
Failed handwheel stages were charged the original 720/360-second caps, producing
a zero median paired reduction. [Frozen scorecard](scorecard.json)

| Case | Kernel observed build + edit (s) | Blender observed build + edit (s) | Frozen outcome |
| --- | ---: | ---: | --- |
| Handwheel | 212.933 + 84.316 | 114.006 + 74.797 | Both tools rejected at native re-export checks |
| Impeller | 55.105 + 56.908 | 68.623 + 61.466 | Both accepted, kernel 13.90% faster |
| Terrain with tunnel | 127.321 + 81.037 | 117.591 + 76.713 | Both accepted, kernel 7.23% slower |

The table shows observed times, including failed attempts. The scorecard applies
the failure caps. Fresh Sol 6.1 medium agents used the fixed case order, matched
briefs, CPU reference kernel and headless Blender. Both initial artifacts were
frozen before revision disclosure. Discovery, checks, sealing and completion
were timed. All cases and outcomes are retained. These are disclosed v7 tasks
on a shared host. [Frozen plan](plan.json) · [Evidence archive](independent-evidence.tar.gz)

The published archive omits 12 raw agent session logs that contain private
machine and session context. All 96 other entries are unchanged, including
the trace summaries with the original log digests. The [manifest](manifest.json)
checks the published files. The original archive had SHA-256
`a15db6744f6ecc1990ff911190ebc9ef6e661355917386727bbdabc07d50f1f8`.

## Handwheel findings

Both submitted handwheel OBJs pass the unchanged external geometry grader.
The frozen supervisor fails their native reopening for different reasons.

- The kernel agent declared a 0.001 metre export scale in its sealed receipts
  and delivery notes. The supervisor expected an undocumented sidecar filename
  and exported at scale 1. A supplemental fresh reopen using the sealed
  declared scale passes the original strict equivalence check in both stages.
- Blender's supervisor export writes six decimal places. The contestant retained
  full native coordinate precision, exposing differences up to 3.214e-7 metres
  against a 1e-7 metre equality threshold. A replacement evaluated-mesh exporter
  writes 17 significant digits. Both fresh reopens pass the same threshold with
  maximum sampled distance 6.94e-18 metres. Its modifier, instance, mirror, unit
  and overwrite checks also pass. Native and submitted files retain their hashes.

These supplemental checks preserve the primary failed score. They establish the
re-export defects and the repairs. [Follow-up validation](followup-validation.json)

The kernel handwheel also incurred genuine authoring overhead. Its selected
1e-9 cubic metre volume tolerance rejected a represented-coordinate error of
1.77537e-9. Native volume integration was correct. Switching source units added
an arithmetic-domain mismatch for nearly collinear profile triangles. The agent
eventually delivered an indexed construction. SDK measurement failures now expose
actual values, expected intervals and error magnitude, with five focused tests
passing. Guard predicates are preserved.

The impeller agent used the new indexed-cage drawing and guarded local edit.
Its win supports further work on that interface. Terrain remained slower, and
the handwheel's observed time remained substantially higher. The six-case
held-out target remains unmet. [Latest held-out result](../../confirmation-results/v7/README.md)
