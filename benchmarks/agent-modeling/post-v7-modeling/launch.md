# Disclosed post-v7 development run

Run from the workspace root. This is a fixed repeated look at known v7 cases,
not a held-out batch. Preparation does not build, open a modeling engine, create
an agent or disclose a case to a contestant.

```sh
python3 benchmarks/agent-modeling/post-v7-modeling/prepare.py --binary EXISTING_VALIDATED_BINARY
```

Keep the returned `run_dir` as `RUN`. Its `results/plan.json` freezes every SDK
file, existing binary, shared handoff, supervisor script and source case/grader
hash. The six original shared public handoff files retain their locked v7 source
hashes. The generated contract appends the explicit unit/export convention for
both arms; its candidate hash is recorded separately. The corrected high precision
Blender exporter source and generated script hashes are frozen too. The current public SDK replaces the old SDK as a
whole, without case-specific advice. Candidate copies are read only. Never edit
the frozen candidate during this comparison or overwrite earlier evidence.

Root controls launches; these commands do not launch contestants automatically.
Use fixed order **c01 handwheel (Blender first), c02 impeller (kernel first),
c05 terrain (Blender first)**. For each case:

1. Run `python3 RUN/open_case.py cXX`. It verifies candidate hashes, requires
   previous fixed cases' independent audits, and exposes only this brief.
2. Record `python3 RUN/host-load.py initial-start`. Spawn fresh agents named
   the exact `contestant_roles.cXX.kernel` and `contestant_roles.cXX.blender`
   names from `RUN/results/plan.json`, model `gpt-6.1-sol`, reasoning
   `medium`, in the prescribed first-tool order. Give each only its own
   `RUN/cXX/ARM/initial` directory and its contained public files. Build caps are
   720 seconds. No repository, graders, targets, old work, cross-arm access,
   communication or additional agents. Enforce the cap and write
   `RUN/cXX/ARM/initial.timeout` on timeout.
3. After both build turns are terminal, run
   `python3 RUN/finish_stage.py cXX initial`. This retains traces and source
   manifests, independently reopens native files, freezes original source, and
   only then copies the original native file and revision brief into `edit`.
4. Record `python3 RUN/host-load.py edit-start`. Follow up the same arm agents
   with only their own `edit` directory. Edit caps are 360 seconds; write
   `RUN/cXX/ARM/edit.timeout` on enforced timeout. Native edits must start from
   the frozen original native; a fresh recreation is not an accepted edit.
5. After both edit turns are terminal, run
   `python3 RUN/archive_case.py cXX` then
   `python3 RUN/independent-case.py cXX`. These reuse the v7 graders and
   failure-tolerant native/process/physical checks without policy changes.
6. Release completed evidence to an independent reviewer named
   the exact `reviewer_role` from `RUN/results/plan.json`. The reviewer examines both arms and stages,
   records absent/failed submissions explicitly, and provides the same signed
   manual native-edit review as v7. Run
   `python3 RUN/record-review.py cXX ABSOLUTE_OBSERVATIONS_JSON` and
   `python3 RUN/sign-review.py cXX`. No next case before its independent audit.

After all three cases, including failures, run
`python3 RUN/trace_scope.py`, then `python3 RUN/independent-score.py`.
The scorer refuses fewer than all three terminal edit freezes. Results and
archives stay under this new run's `results` directory. There is no publication
action in this setup. Root separately reviews and publishes the complete result.

Acceptance requires all 12 stages, exact frozen candidate/archive/source hashes,
complete terminal model/effort/usage trace evidence, physical grades, fresh native
reopening with equivalent surfaces, and signed native edit decisions. Failed or
missing stages charge the original cap. The predeclared continuation gate is
three kernel paired-total wins and at least 25% median paired reduction with full
acceptance; passing it only permits considering separately frozen further
work. Report the complete disclosed development outcome once regardless of gate.
Repeated exposure, shared-host activity and multiple simultaneous SDK changes
limit interpretation. Do not rename this result as held-out confirmation.

## Next-freeze correction

This setup leaves the completed `post-v7-modeling-stzx_bvt` timed evidence and its
`results/preparation.tar.gz` untouched. It prepares a new candidate only. Each new
run has unique frozen role names; read `RUN/role-instructions.json` for role names
and initial/edit prompt templates. Never reuse previously completed contestant
roles, which would contaminate timing and context. The same fresh arm agent still
continues from build to edit, under the original workflow-start timing policy.

Both arms receive the amended contract before initial disclosure. Kernel native
units default to metres; an optional `metres_per_model_unit.txt` declares one finite
positive factor. The sidecar is frozen and copied with the initial native input;
its presence and contents must be preserved through revision. Invalid declarations
fail closed with a clear native-process evidence error. No scale is inferred from
submitted surfaces. Blender re-export uses evaluated current-view-layer mesh
occurrences in world XYZ times `scene.unit_settings.scale_length`, preserving
mirrored winding and writing 17 significant digits. Physical graders and all
tolerances remain unchanged.
