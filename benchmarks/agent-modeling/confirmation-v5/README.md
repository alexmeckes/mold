# Frozen conditional confirmation v5

Curator-only independent six-case holdout with hidden native revisions. Read [protocol.md](protocol.md) for conditional use, isolation, disclosure, timing and acceptance, and [native-audit.md](native-audit.md) for independent native verification. No contestants have run.

Verify source/package hashes from workspace root:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v5/verify_freeze.py
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v5/test_grade.py
```

External geometry/control commands are in the protocol. Keep all task and grader content private from candidate developers and contestants until their authorized disclosure boundaries. Use fresh ignored output directories and preserve all earlier evidence. Curation uses existing Python plus numpy; no build, native tool or GPU run is needed or implied.
