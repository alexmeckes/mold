# Frozen independent confirmation v7

Six new held-out game-modeling builds and substantive hidden local native edits, authored independently after the supervisor reported the development gate met and the candidate SDK/binary frozen. No contestants or native modeling tools ran during curation. See [protocol.md](protocol.md) and [native-audit.md](native-audit.md).

Read-only verification from the workspace root:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v7/verify_freeze.py
```

The physical grader is byte-identical to v6. The final retained matrix has 144 matched outcomes, with its one real reference-triangulation correction and bounded focused rerun disclosed in [check-summary.json](check-summary.json). All eight curator unit tests pass. [curation-provenance.md](curation-provenance.md) records exclusion, prior looks and limitations. No effectiveness inference follows from these checks. Keep the package private until the disclosure boundary, and preserve all prior confirmations and evidence.
