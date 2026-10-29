# Fresh-agent entry audit

Audited the root README, AGENTS.md, CONTRIBUTING.md, agent guide, agent workflow,
Python SDK guide and implementation-status routes. Checked source only to resolve
client and discovery-layer scope. The initial audit was read-only; root subsequently
authorized the bounded SDK discovery-cache fix described below.
Other agents were editing documentation concurrently; findings below describe
what the auditor encountered, not a final post-edit link audit.

The documented route is workable: select a feature, discover its operation or
command envelope, execute a small reference session, inspect results and recover
failed or stale requests. Named output roles and count-checked targets were
sufficient throughout; no generated numeric entity IDs were authored.

## Findings sent to the documentation editors

1. **Python convenience API scope needed an explicit ordinary-session boundary.**
   `Client.call()` supports precise request transport and observed revision
   tracking. `apply`, `prepare`, `inspect`, `resolve_target`, `preflight` and
   `Preview` emit ordinary commands. The SDK and workflow guides originally did
   not clearly state this. Runtime confirms ordinary `Client.inspect()` rejects
   inside precise mode and `call({"command":"precise_inspect"})` works.
   No precise `Preview` wrapper exists. Documentation clarification is sufficient.
2. **Feature-stack discovery could name its outer envelope.**
   `describe_command("precise_feature_stack")` returns `unknown command name`:
   this is a nested document command. `describe_command("precise_apply")`
   publishes the required request schema including stack actions;
   `precise_inspect_features` discovery works. The feature guide originally
   recommended generic command discovery adjacent to a nested-command example.
3. **Two implementation-plan sentences needed narrower historical/fixture scope.**
   Its earlier connected-surface section still said finished-shell acceptance
   needed a precision extension, while the file's newer sections record the
   accepted explicit precise canopy. Its remaining production shell/export
   dependency needed to identify original-panel/Y finishing, rather than imply
   all precise shell/export support remains absent. Findings sent to root.
4. Root independently found and corrected the script-guide tail's stale pending
   connected-surface wording and the documentation-index entry priority. The
   auditor confirmed the newer current-status page clearly separates ordinary
   f32 failures, accepted precise canopy controls and open panel/Y fidelity.

No unsafe automatic-retry advice was found. The guide correctly distinguishes
pending-response recovery, identical-ID receipt replay, corrected-intent request
IDs, stale previews and current-state inspection. Layer ownership and linked
source entry points were understandable. No claim of complete local-link or
all-feature coverage is made here; root owns final documentation link checks.

## Runtime checks and retained evidence

All runtime geometry checks used the existing `target/release/mesh-cli` with
**explicit CPU reference execution**. Metadata pins revision
`97b86159abbfeb5c1de90acb7d6fcf4ae9436f89` and executable SHA-256. No rebuild,
optimization, recorded-driver rerun or retained-evidence overwrite was performed.

- `target/release/mesh-cli run --reference < docs/examples/modeling.jsonl`:
  8 requests, 8 successful responses.
- `target/release/mesh-cli run --reference < docs/examples/precise-surface-solids.jsonl`:
  5 requests, 5 successful responses.
- `target/release/mesh-cli run --reference < docs/examples/precise-feature-stack.jsonl`:
  8 requests, 8 successful responses.
- `target/release/mesh-cli run --reference < discovery.requests.jsonl`:
  capabilities, ordinary/precise operation contracts and focused precise request
  schemas returned; nested-command discovery rejected as described above.
- `python3 artifacts/local/agent-entry-audit-20261029T062425Z/recovery_audit.py`:
  30 SDK-driven requests including 7 expected rejections. Checked wrong target
  count, private preview inspection, stale/consumed token, identical request-ID
  replay, changed-command ID conflict, valid dependent extrusion, undo/redo,
  explicit precise transport, invalid stack-edit atomicity, precise prepare and
  commit, replay after undo, and precise native save/load with parameter inspection.
  Initial audit authoring omitted `expected_revision` from `precise_load`;
  runtime `describe_command` exposed that required field. The reproducible final
  run retains the malformed request as an expected rejection, then reloads with
  the correct schema. See `recovery.summary.json`, raw responses and schema.
- `PYTHONPATH=sdk/python python3 docs/examples/agent-workflow.py --binary target/release/mesh-cli --out artifacts/local/agent-entry-audit-20261029T062425Z/guarded-example`:
  passed on the example's default explicit reference path, including goal checks,
  preview overlay, commit, native save and GLB export. See its `summary.json`.
- `python3 -m unittest discover -s scripts -p test_mesh_client.py`:
  7 Python transport tests passed in 2.405s. See `client-tests.log`.

GPU execution and the full workspace suite were **not run** in this docs-only audit.
These checks establish bounded protocol examples and recovery behavior, not
performance, broad geometry acceptance or an agent-success benchmark.

## SDK discovery-cache fix authorized after the read-only audit

Runtime reproduced a client defect: caching ordinary `subdivide` and `extrude`,
then entering precise mode, left `describe_operation` serving the ordinary
contracts. Direct runtime `subdivide` had changed and direct runtime `extrude`
correctly rejected. `discovery-cache-before.json` retains the pre-fix contracts
and client source hash; the executable stayed unchanged.

Changed only `sdk/python/mesh_kernel.py` and `scripts/test_mesh_client.py`.
The shared response receiver clears cached operation descriptions after a
successful `precise_begin` or `precise_load`, including responses received by
`recover()`. Rejected transitions preserve the prior cache. Request routing,
mutation retries and ordinary convenience-method behavior remain unchanged.

Final focused verification:

- `python3 -m unittest discover -s scripts -p test_mesh_client.py`: **9 tests
  passed in 3.051s** (`client-tests-after.log`). New coverage checks immediate
  and delayed transitions for both commands, continued caching between
  transitions, no request resend, and rejected-transition cache preservation.
- `python3 artifacts/local/agent-entry-audit-20261029T062425Z/discovery_cache_audit.py after`:
  existing CLI / explicit CPU reference now returns the current precise
  `subdivide` contract and rejects `extrude`. A precise save/load also clears
  populated discovery cache and then returns current runtime discovery.
  See `discovery-cache-after.json`.
- Re-ran `recovery_audit.py` with the final client: 30 records and all 7 expected
  rejections pass, including precise recovery and ordinary token behavior.
- `git diff --check -- sdk/python/mesh_kernel.py scripts/test_mesh_client.py`:
  passed. Final changed-source hashes: `client-fix-source-hashes.json`.

No Rust build, GPU execution or full workspace suite was required or run.
