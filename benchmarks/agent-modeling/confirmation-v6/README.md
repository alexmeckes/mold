# Frozen independent confirmation v6

Curator-only new six-case game-modeling holdout for the preexisting effectiveness decision. The supervisor states the development gate was already met. No contestants or native tools ran during curation. See [protocol.md](protocol.md) for disclosure, timing and acceptance, and [native-audit.md](native-audit.md) for independent native verification.

Verify from workspace root:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v6/verify_freeze.py
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v6/test_grade.py
```

Keep all task and grader content private until its authorized disclosure boundary. Controls and grading use existing Python and numpy, with no engine, build or GPU. Use fresh ignored local output directories; preserve earlier packages and evidence. No effectiveness inference follows from package validation.
