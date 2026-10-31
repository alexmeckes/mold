# Precise cutting — scoped verification

Implemented plane trim with holed caps, separated bisect halves, read-only
section profiles and bounded convex prismatic cuts. Optimization remains paused.
See the [API guide](../../docs/precise-cutting.md) and [exact summary](summary.json).

[Baseline viewer](baseline-viewer.html) · [Changed viewer](changed-viewer.html)

![Changed intake](changed.png)

## Completed checks

- Trim, bisect and profile-cut fixtures complete baseline/change/return and
  native recovery on explicit CPU reference and Apple M5 Pro / Metal.
- The original joined intake passes baseline recovery, including byte-identical
  native resaving. Both its baseline and changed geometry pass independent
  volume, source-surface, attribute, edge, cap/wall, topology and support checks.
  Both states export byte-identical CPU/Metal GLBs.
- The changed intake saves its complete two-transaction checkpoint on both
  executors. Eight invalid apply/prepare requests per executor preserve published
  geometry, controls, roles and revision.
- A separate actual-Metal probe extracts the cut collar's section and constructs
  a new sweep using the exact returned profile and frame. Its hole is retained.
- Root reviewed baseline and changed actual-Metal exports. This is static
  geometry review, not a material/UV appearance certification.
- The workspace remainder passes 2,408 tests, with six ignored diagnostics and
  one stale capability-list assertion excluded. The exact three-name test-only
  correction passes its focused rerun. Focused geometry/document/CLI/device
  checks, 405 Python tests, strict Clippy, formatting and protocol smoke also pass.
  [Command records](checks.json) preserve the original stale-test failure.

The largest observed native checkpoint is 51,289,335 bytes, below the unchanged
64 MiB bound. Complete changed checkpoints use compact JSON, without pruning
history or baking the source. Original controls, precision and resource guards
were preserved.

## Deliberately unfinished verification

The exhaustive intake recovery run was stopped because it repeatedly regenerated
the entire stack during native validation. It did not finish the full native
history/ledger comparison after rejected commands, changed-state reopening and
undo/redo, or the returned intake and its three-transaction checkpoint. The final
whole-run paired comparator and cache/source guards also did not complete.
**Full original-intake recovery acceptance is not claimed.** The completed checks
above remain useful independently; the small fixtures cover full recovery.

## Reproducibility and retention

[evidence.tar.gz](evidence.tar.gz) contains the original protocols, frozen controls,
source overlay, completed small-case reports, interrupted-run summary, compressed
native states, independent diagnostic/probe and check logs. The
[archive manifest](archive-manifest.json) records member sizes and hashes.
[Native compression](native-compression.json) preserves exact checkpoint bytes.
No compiled executables, build caches or worktrees are retained.

The executable is pinned in the original metadata. The
[post-stop source audit](source-audit.json) confirms runtime sources stayed
unchanged; subsequent edits are documentation and the
[exact test-only correction](test-only-correction.patch). This audit is distinct
from the interrupted driver's final guard. Original failed/interrupted logs are
retained honestly, without converting them into a full acceptance result.

Future changes default to focused checks, one representative workflow and one
native roundtrip when relevant. Exhaustive repeated-history matrices are opt-in;
see [CONTRIBUTING](../../CONTRIBUTING.md).
