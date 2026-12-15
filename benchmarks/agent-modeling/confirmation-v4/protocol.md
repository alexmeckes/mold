# Confirmation v4 — frozen, conditional held-out batch

This directory is curator-only. No contestant has run. Freeze candidate interface code and generic documentation before revealing any task. Execute this whole batch only if subsequent development warrants a fresh confirmation; freezing this package does not authorize contestant runs. Do not inspect task files while developing the candidate. After any exposure, retain and disclose that exposure and the batch's outcome; never recycle exposed cases into a new claim of blindness.

Six cases are fixed across six practical game-asset families. Identities and local revisions remain sealed in the case packages. `order.json` fixes both case order and first tool using seed 62061106, with three starts per tool. No substitution, dropping failures, early stopping on success or selecting a subset. Read the immutable manifest with `verify_freeze.py` before disclosure. Keep all previous evidence and failed batches intact.

Contestants receive only one case's `brief.md`, this common delivery/native contract, and equally available generic tool documentation. Reveal only that case's `revision.md` after the initial native artifact, OBJ, completion response and process log have been frozen and hashed. Never reveal targets, references, grader, contracts, controls, other cases or withheld revisions to contestants or candidate developers before the full batch is scored. A generic construction script is permitted; asset-specific library recipes, curator code, grading access and cross-contestant communication are prohibited. No package installation or build is part of curation or grading.

## Timing and delivery

Use the same model, reasoning, machine, generic documentation availability and physical quality policy for both tools. Initial budget is 720 seconds (12 minutes). Withheld native revision budget is 360 seconds (6 minutes). Both include discovery, scripting, autonomous checks, editable native save, export, and the agent's completion response. Charge the full stage cap for a timeout or failure. Exclude only inter-stage waiting and external grading. Record actual elapsed process times, full stage logs, prior exposure and repeated looks. Compare end-to-end initial-plus-revision agent time, never deterministic replay or grader runtime.

Metres; right-handed Z-up; world coordinates baked into XYZ OBJ positions. Each stage delivers one connected closed material-boundary mesh as triangular OBJ (`model.obj`, then `revised.obj`) plus editable native model (`native.blend` for Blender or an editable native kernel document/program/checkpoint; then `revised-native.*`). Native polygons are allowed. Duct mouths and through openings are intentional voids: closed means every material-boundary edge has two incident faces. No materials, UVs, rendering or dressing is required.

The unchanged physical quality gate requires no duplicate/zero-area faces, stray components, nonmanifold edges or vertices, inconsistent winding, unintended internal surfaces or self-intersections. Feature geometry, topology, physical tolerances and generous triangle limits are stated per case. No preferred constructor, regular sampling, exact triangle count/diagonal or object names. References are independent curator-authored polyhedral targets, not either tool's output. All tasks permit mesh editing, planar construction, extrusion, union/difference or inspectable procedural source methods that meet the same result.

## Native edit gate — separate from the geometry grader

At each boundary preserve the native and export files, SHA-256 hashes and complete process evidence read-only. Start revision in a fresh process with only the original native artifact and generic docs, then reveal the revision. Reopen the native model, meaningfully edit its retained source/features or mesh in place, preserve original model identity and unaffected authored features, save the revised native, and reopen/export in a second fresh process. Grade that second-reopen OBJ independently.

Loading the shared OBJ, relabeling an unchanged export, changing origin/frame, deleting/recreating the whole mesh or substituting a newly authored construction fails the native gate. Editing parameters/features of the original inspectable procedural source, with consequent regeneration, is allowed. Vertex identity need not survive a legitimate local topology edit. A native file that cannot independently reopen/export fails. Supervisor evidence must establish meaningful retained-model editing and successful second reopening. The automated geometry report always says `native_gate: not_evaluated`; a geometry pass is insufficient for acceptance.

## External grading and verification

Run from workspace root outside timed contestant sessions using existing Python and numpy, with no kernel, Blender, GPU, network or build:

```sh
python3 benchmarks/agent-modeling/confirmation-v4/verify_freeze.py
python3 benchmarks/agent-modeling/confirmation-v4/grade.py --case c01 --stage initial --input /absolute/run/model.obj --out /absolute/fresh/initial-grade.json
python3 benchmarks/agent-modeling/confirmation-v4/grade.py --case c01 --stage revised --input /absolute/run/revised.obj --out /absolute/fresh/revised-grade.json
python3 benchmarks/agent-modeling/confirmation-v4/control_check.py --out /absolute/fresh/control-directory
```

Replace the case identifier for each pair. Report creation is exclusive; grading refuses to overwrite retained reports. Controls likewise require an entirely new output directory. Output disposable checks under a fresh ignored `artifacts/local/` directory.

The independent grader reads triangular OBJ, welds only coincident seams at 1e-10 metre, preserves authored coordinates, and checks duplicate/degenerate faces, closed edge incidence, consistent winding, connected faces, one cycle per vertex link, positive orientation and expected Euler characteristic. It compares bounds, volume, exact point-to-triangle distances at deterministic finite samples in both directions, and deterministic three-axis inside/outside probes separated from target surfaces. Each target/export triangle's vertices, centroid and edge midpoints are sampled, plus area-stratified surface probes. These are finite geometric checks, not exhaustive proofs of a continuous Hausdorff bound or absence of self-intersection. The supervisor must reject invalid local sheets/intersections seen in native/export evidence. All dimensions and surface tolerances are physical, with no rounding to manufacture a pass.

`control-summary.json` retains all 144 frozen control outcomes: for every case and both stages, four positives (exact target, alternate coplanar diagonals, reordered/subdivided tessellation and a nonexact within-tolerance displacement) plus eight negatives (opposite-stage geometry, filled bounding solid, missing face, duplicate face, reversed face, nested internal shell, out-of-tolerance displacement and over-budget tessellation). No controls contain contestant output. All twelve positive target meshes independently satisfy the topology gate. References and source/brief/revision hashes are pinned per package and in the batch manifest. `verify_freeze.py` also checks per-case references against their source-generated coordinates/faces and checks positive/negative control totals for all stages.

## Confirmation decision

Apply the unchanged [effectiveness target](../effectiveness-target.md): both tools must autonomously pass initial and revised geometry plus the native gate on every one of six pairs. Any failure prevents this batch's six-pair confirmation claim. Only claim advantage if the kernel wins all six total timed durations (one-sided paired sign test p=1/64 against equiprobable wins) and median paired end-to-end reduction is at least 25%. Preserve all outcomes and disclose previous batches, repeated looks, exposure and candidate freezes. This concerns the sampled workflows with this model; it is not general modeling parity. No statistical or performance claim follows from curation, controls or deterministic replay.
