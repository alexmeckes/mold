# Confirmation v1 — frozen held-out batch

This directory is curator-only. Contestants receive `brief.md` for one case only,
then that case's `revision.md` only after the initial native/export artifacts have
been frozen. Do not expose grader code, analytic references, other cases, or hidden
revisions to contestants or candidate-interface developers before batch scoring.
Case order and which tool starts first must be fixed using seed 81637 before runs.
All six cases form one confirmation, including failures; no case substitution.

Use the candidate interface frozen before disclosure. Same model, reasoning,
machine, tools' generic documentation access and budgets on both sides. A generic
mesh construction script is permitted; task-specific library helpers, curator
reference code, grading access and cross-contestant communication are prohibited.
No code or dependency installation is part of this curator package.

Each tool gets 12 minutes initial modeling and 6 minutes withheld native editing,
including discovery, scripting, native save, shared export and autonomous checks.
Timeouts/failures consume the full stage cap. Stop each clock only when all stage
artifacts and the agent's completion response exist. Exclude wait between stages
and external grading. Record actual process times and any prior exposure/repeated
looks. Apply the unchanged physical quality policy to both tools. No performance
claim follows from deterministic replay or grader execution time.

## Common contestant delivery contract

Metres; right-handed Z-up; no materials, UV, rendering or scene dressing required.
Deliver one connected mesh as triangulated `model.obj` with XYZ vertex coordinates
baked into the stated world frame, plus `native.blend` for Blender or an editable
native kernel document/program/checkpoint. OBJ is a grading export; native geometry
may retain polygons. Geometry must have no duplicate faces, stray components,
nonmanifold edges, zero-area faces or unintended internal surfaces. All cases state
whether closed or open. Source construction must remain inspectable and editable;
an export alone or opaque replacement with a newly authored result fails native
acceptance. Any implementation route meeting the geometric target is acceptable.
Surface tolerances refer to physical distances and include approximation error;
no exact vertex count, diagonals, regular sampling or object names are required.

At stage boundary retain files read-only, hashes and completed process logs. Start
the revision in a fresh process with only the original native artifact and generic
docs, then reveal the hidden revision. Reopen the native, edit its retained source
or mesh, save `revised-native.*` and export `revised.obj`. Native validity requires
supervisor evidence of successful fresh-process reopen, a meaningful inspectable
source/mesh edit, and successful second reopen/export after saving. Export after
second reopen must independently pass the revised grader. A full construction
replacement, changed origin/frame, unchanged export relabeling or reopening only
the shared OBJ fails the native gate. Kernel recipe replay on native load is allowed.
For direct native mesh editing, vertex identity need not survive topology changes.

## External grading

Run from repository root, never inside a timed contestant session:

```sh
python3 benchmarks/agent-modeling/confirmation-v1/grade.py --case c01 --stage initial --input /absolute/run/model.obj --out /absolute/fresh/initial-grade.json
python3 benchmarks/agent-modeling/confirmation-v1/grade.py --case c01 --stage revised --input /absolute/run/revised.obj --out /absolute/fresh/revised-grade.json
```

Replace `c01` with each case ID. Requires existing Python + numpy; no kernel,
Blender, GPU or network. Reports refuse to overwrite existing files. The grader
reuses the retained enclosure OBJ reader and line/triangle intersection routine;
those dependencies are included in `freeze.json` hashes. Geometry checks: welded
connectivity, consistent winding, Euler characteristic, boundary count, exact
point-to-triangle physical distance in both directions, boundary-curve distance,
and closed-case volume/occupancy. Reference meshes sample independent mathematical
targets, not either tool's outputs. The finite sampling is a bounded geometric
assessment, not an exhaustive proof of self-intersection freedom; supervisor must
reject duplicate/intersecting local sheets observed in native or export evidence.
Native acceptance is an explicit separate gate; grader `passed` alone is insufficient.

Acceptance for a paired case requires both stages and native gate on both tools.
A case failing on either side prevents the six-pair confirmation claim; preserve
and disclose it. Only claim advantage if all six pairs meet the quality gate,
kernel total timed duration wins on all six, and the median paired reduction is
at least 25%, following [the target](../effectiveness-target.md). Disclose earlier
confirmation batches and repeated looks. This batch tests this model's sampled
workflows, not general modeling parity. No scoring has run at curation time.
