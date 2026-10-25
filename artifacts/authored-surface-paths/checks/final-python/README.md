# Final Python checks

Root ran `python3 -m unittest discover -s scripts -p 'test_*.py'` from the
workspace root after the authored-path workflow inputs froze. All **67 tests**
passed. [summary.json](summary.json) records the command, exit status and every
Python script hash; those files were unchanged during this run.

This is CPU Python unittest execution. Runner tests print mocked smoke labels,
including `gpu-smoke`; those labels are not actual GPU evidence. Actual Metal
checks are recorded separately in the full gate and paired workflow.

The earlier full-gate Python stage ran 66 tests. This final run includes the
additional closed-volume verifier regression after the thicker-shell fixture.
