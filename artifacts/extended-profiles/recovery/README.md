# Native authoring-cage recovery and derived finishes

This is the successful 2026-10-24 audit from
`artifacts/local/extended-profiles-cage-audit-20261024`. The Sol 6.1 workflow agent
executed the recorded driver against explicit reference and actual Apple M5 Pro /
Metal backends; root reviewed the driver, original protocol and final summary and
independently validated all six fresh GLBs. `summary.json` includes the exact
command, input hashes and executor reports. The final CLI SHA256 is
`4ddb36baf7bb4b347d614c62166680eee2882719ad8d41774caea3edbde5b887`.

This audit deliberately reuses and rechecks the six completed baseline stages and
Y recovery from [the original staged workflow](../workflow/README.md). That run
failed only at saving the finished surface with its full history under the native
64 MiB bound; its original files are not rewritten or relabeled as a successful
run. The resume audit records their hashes and checks the negative save response.
The [separate final API audit](../checks/final-api/README.md) also executes the full
recipe afresh with the final CLI on both backends.

Fresh execution in this audit builds the 930-face authoring cage and checks:

- Private preview/discard and replay without publishing the preview.
- Pole-only and combined depth/pole geometry changes independent of allocated IDs,
  including the expected physical junction depth.
- Rejected-edit rollback of the complete native payload, except the documented
  monotonic allocator watermark; undo/redo and native continuation.
- Native baseline and changed cage reopening, followed by full recipe replacement
  using the checkpoint's saved parameters, yielding closed 7,720-quad finishes.
- Exact canonical baseline geometry and byte-identical baseline GLB versus the
  earlier independently staged finish; a genuine coordinate change for the
  edited finish; exact raw mesh and GLB equality between reference and Metal.

The overall comparison includes **14 raw mesh pairs and 10 GLB pairs** across
recorded and fresh evidence. Fresh audit files contain six mesh snapshots and
three GLBs per executor; the other snapshots remain in the original staged run.
Khronos validation of all six fresh GLBs reports zero errors and zero warnings
in [the validation report](../checks/recovery-gltf-validation.json).

Baseline authoring checkpoints are 12,685,912 bytes (reference) and 12,688,952 bytes
(Metal); changed checkpoints are 26,534,156 and 26,540,236 bytes. Persist these
cages **together with `program.jsonl`**; the detailed mesh is a derived artifact.
This does not promise unlimited native history or successful high-detail native
persistence. No checkpoint bounds, storage design, or geometric tolerances changed.

`retention.json` records original/stored hashes and byte counts. Large JSON uses
lossless deterministic gzip. Paths in historical commands refer to that local
run; future runs must use a new output directory under `artifacts/local/`.
