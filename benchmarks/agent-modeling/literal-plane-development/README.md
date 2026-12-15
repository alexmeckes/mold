# Literal plane editing development comparison

Fresh Sol 6.1 medium agents completed three disclosed build and hidden-edit tasks.
Both tools passed all six stages each, including independently reviewed native edits.
The kernel won all three pairs with 32.51% lower median paired time.
This meets the predeclared threshold for opening a fresh held-out batch.

| Task | Kernel build + edit (s) | Blender build + edit (s) | Time saved |
| --- | ---: | ---: | ---: |
| Wedge-depth oval mooring link | 74.2 + 46.9 | 81.6 + 64.6 | 17.2% |
| Cross bored junction block | 55.2 + 51.3 | 92.4 + 65.3 | 32.5% |
| Tapered cargo-pod hull | 50.0 + 28.1 | 73.6 + 56.6 | 40.0% |

The kernel block agent authored literal stock and cutter bounds, then discovered
`edit-box-faces` and changed four cutter bounds in one retained native revision.
The link agent authored its own polygon samples and used `edit-profile-corner`.
Its timed trace did not exercise the new `polygon_loop` helper.
The cargo agent used the existing rectangular-section constructor and local edit.
All three cases used the same frozen SDK, explicit CPU reference execution,
headless Blender 5.1.1, machine, budgets and shared utilities.
Tool discovery, failed attempts, local checks, sealing and final responses count.
Independent external grading and waiting between stages are excluded.

These cases were disclosed development tasks. The previous stock/cutter attempt
won two pairs with 5.65% lower median time. Shared-host variation and repeated
development looks limit causal attribution to the new interface.
The six-case confirmation result remains a separate measurement.

[Scorecard](scorecard.json) · [Fixed rule](gate.json) · [Frozen candidate](plan.json) ·
[Independent reviews and supervisor scripts](supervisor.tar.gz)

## Focused implementation checks

The batch API selects exact literal planes from the original drawing, checks
counts and shared endpoints, preserves source and native topology/attributes,
and publishes only after full quality checks and a separate native reopening.
The retained junction-block replay passed on CPU reference and Apple M5 Pro Metal.
Both exports matched the prior independently graded parameter edits byte for byte.
[Replay evidence](block-replay.json) · [Replay driver](replay.py)

Checks executed with the existing release binary include six batch-edit tests
(including frozen-domain moves, shared stock/cutter planes, rejected partial
batches, material no-ops, attribute tampering and a changed source), seven legacy
box-face tests, four polygon-loop tests, four outline tests, and two drawing
discovery tests. The CLI batch command was also exercised on the retained block.
The polygon helper tests built and reopened sketch, prism and plane-capped models.
Documentation file links and `git diff --check` passed.

Run disposable replays from the repository root with

```sh
PYTHONPATH=sdk/python python3 -B benchmarks/agent-modeling/literal-plane-development/replay.py
```
