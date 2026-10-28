# Building shell modeling evidence

**Passed:** baseline and changed L-house workflows on CPU and actual Metal, with
exact mesh, ID, assembly and export agreement. [Open the comparison](workflow/viewer.html).

See [verification](verification.md) for scope, review findings, executors and
checks. [Attempt 1](attempt-1/summary.json) preserves the original checker failure;
[diagnosis](diagnosis/post-fix-checks.json) identifies and independently rechecks
the exact boundary-predicate correction.

Native checkpoints and protocol streams are losslessly gzip-compressed. Unpack
native JSON before loading. Disposable reruns belong in fresh `artifacts/local/`
directories, never over these retained records. Optimization remains paused.
