# Checked handoff development comparison

Preparation currently awaits root's notification that current SDK review and
replays have passed. Do not freeze or launch contestants before that notification.
No Rust build is part of this setup.

```sh
python3 benchmarks/agent-modeling/checked-handoff-development/prepare.py --binary target/release/mesh-cli
```

Preparation verifies the unchanged validated binary hash and original v7
supervisor/shared-source provenance. It freezes the current complete SDK and both
current checker/sealer scripts, generated shared contract and handoff docs,
corrected high precision Blender exporter, case/grader hashes and all 18 generated
supervisor scripts in a fresh ignored run directory. It launches no contestants
or modeling processes. Original records and replay scripts/results are untouched.

Both arms receive the identical full SDK through `sdk`, the same check_handoff.py,
seal_delivery.py and general docs/utilities in initial and edit directories.
Blender receives no `mesh-cli` link. Both arms author independent design checks and
run:

```sh
PYTHONPATH=sdk python3 check_handoff.py --directory . --spec checks.json
```

The shared docs explain general declarative checks, batched occupied-interval
probes, expected hashes and passing-only sealing. There are no task recipes or
case hints. Native reopening, identity and meaningful original-model editing
remain producer and supervisor responsibilities. The external physical graders,
all quality tolerances and atomic SDK guards remain unchanged. Caller-authored
panel checks must not assume that a Blender export has the original target's
vertex count or triangulation.

Use the returned directory as `RUN`. Read `RUN/results/plan.json` and
`RUN/role-instructions.json`; use their exact unique contestant and reviewer
roles and prompt templates. Each arm starts with a fresh `gpt-6.1-sol`, `medium`
agent, following the original workflow-start timing policy. Never reuse roles
from previous comparisons. Fixed order:

1. c01 handwheel: Blender first.
2. c02 impeller: kernel first.
3. c05 terrain: Blender first.

For each case, only on root's launch direction:

1. `python3 RUN/open_case.py cXX`; verify no earlier case remains unaudited.
2. `python3 RUN/host-load.py initial-start`; launch the two fresh frozen roles
   in fixed first-tool order with only their own `RUN/cXX/ARM/initial` directory.
   Build cap: 720 seconds. Enforced timeout creates `ARM/initial.timeout`.
3. After both terminal turns, `python3 RUN/finish_stage.py cXX initial`. This
   freezes original source/traces, reopens native models and then discloses the
   revision. Kernel's optional unit sidecar is frozen and copied verbatim.
4. `python3 RUN/host-load.py edit-start`; continue the same arm agents using
   only their own edit directory. Edit cap: 360 seconds. Enforced timeout creates
   `ARM/edit.timeout`. Preserve original native identity and unit declaration.
5. After both terminal edit turns: `python3 RUN/archive_case.py cXX`, then
   `python3 RUN/independent-case.py cXX`.
6. Release completed evidence to the frozen reviewer role. Reviewer examines both
   arms/stages and explicit failures, then applies the existing signed review:
   `python3 RUN/record-review.py cXX ABSOLUTE_OBSERVATIONS_JSON`, followed by
   `python3 RUN/sign-review.py cXX`.

After all three fixed cases, including failures, run `RUN/trace_scope.py` and
`RUN/independent-score.py`. Keep results under the fresh run; no publication is
performed by this setup. Failed/missing stages charge the original 720/360 caps.
Discovery, failed attempts, checks, sealing and final responses count; independent
external grading and inter-stage waiting are excluded.

The fixed continuation gate requires all 12 stages accepted, all three kernel
paired total-time wins and at least 25% median paired reduction, with complete
hash/trace/native/physical/signed-review evidence. It permits considering further
separately frozen work; this remains disclosed development. The prior post-v7
primary score failed and remains a separate retained look. Corrected diagnostics
do not replace it, and repeated exposure/shared-host activity limit inference.
