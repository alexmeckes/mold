# Frozen independent-Y fidelity reassessment

This is a **read-only reassessment of twenty previously retained quality reports**:
ten constructed variants measured on each of the previously recorded reference
and Metal executions. No new candidate, geometry execution, GPU dispatch, export
or native recovery was performed for this audit.

All twenty reports fail the adopted `independent-y-fidelity-v1` policy. The limits
are per physical domain: height RMS at most 5% of authored relief, height maximum
at most 15%, normal RMS at most 5 degrees and normal maximum at most 15 degrees.
All four unchanged domains and all 1,156 samples are required. The same statuses
and numeric thresholds match the original proposed-policy audit, which is kept
unchanged as `original-proposed-policy-audit.json`; its “proposed” labels describe
that earlier audit, not a different threshold set.

`retained-reassessment.json` includes every source report's SHA-256 and complete
policy checks. `summary.json` provides the twenty outcomes. `manifest.json`
hashes the retained files and exact policy/oracle source used for reassessment.
The original quality reports remain in the prior evidence bundle, unchanged.
The frozen +10° variant produced no constructed cage/report and is absent;
this audit does not turn its rejection into a measured candidate.

Review found no actionable acceptance-logic bug. Each required domain descriptor
must match the independent oracle in order; coverage and per-domain sample counts
must be complete; each of four metric values must be numeric, finite, nonnegative,
non-boolean and within its authored bound. Missing or changed domains and bad
metrics fail. Unknown/malformed reports can raise an exception rather than yield
a structured failure; they do not receive a pass. The function assesses trusted
measurement reports and does not independently verify those metrics against mesh
geometry. Three focused Python unit tests passed, exercising authored-depth
limits, every domain/metric and nonfinite/invalid values, moved/missing domains,
reduced coverage and reduced sample counts. No code changes were needed.
