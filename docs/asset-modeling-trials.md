# Three practical asset trials

These trials exercise existing modeling APIs against small frozen briefs. Sol 6.1
agents authored a mechanical housing, a building module and a creature head;
the orchestrator reviewed the scripts, reports and rendered exported geometry.
Optimization remains paused. All trials used explicit CPU reference execution.

| Asset | Result | Evidence |
| --- | --- | --- |
| Vented housing | Seven precise features form one closed component: hollow body, chamfer, two rounded vents, connector opening, label recess and pad. Bounds and feature-coordinate checks pass; native mesh reopens exactly. The original export precision gate fails. | [Brief and trial](examples/asset-trials/mechanical/README.md) |
| Door/window wall module | Thirteen separate parts form the asset. Openings, wall volume, recessed door, sill and the 3 → 3.3 height edit pass. Reopening the baseline and applying the same edit reproduces the taller source mesh exactly. | [Brief and trial](examples/asset-trials/building/README.md) |
| Creature head | Closed loft, muzzle sculpt and volume relaxation pass; 32 end-ring vertices stay fixed, symmetry is retained, and muzzle displacement is about 0.175. Two eye instances complete the assembly; source geometry and resolved assembly reopen exactly. | [Trial ledger](examples/asset-trials/organic/TRIAL.md) |

The retained report (`artifacts/asset-modeling-trials/README.md`, archived) includes review
images, the exact binary scope, a compact result summary and compressed evidence.
These are modest assets, not a complete character, textured production pack or
general modeling benchmark. Passing geometry checks does not establish appearance
quality. The review images render actual exported triangles in neutral shading.

## Most common blocker: composing separate parts

Both the building trim and the creature eyes initially intersected another part
inside the same mesh document. The geometry validator correctly rejected those
contacts. The asset briefs intended separate overlapping pieces, so both workflows
now use nonintersecting source meshes and explicit assembly placement. Original
asset dimensions and intended final positions remain unchanged.

The intersection diagnostic now explains both routes: inspect and correct an
unintended collision, or use `assemble` / `export_assembly_glb` for intentionally
separate parts. Connected geometry still needs supported integrated features,
connections or Boolean operations. The [interface guide](agent-guide.md#choose-an-interface)
explains staging, pivots, precision and persistence. No automatic conversion,
intersection bypass or tolerance change was introduced.

The building trial also exposed missing focused discovery for `profile` and
`game_surface`. Both now return their existing complete program-action schemas
and semantic contracts through `describe_operation`. They remain ordinary
program actions, with null direct/selection/edit forms and no direct preflight
support. The full typed `schema` remains available for other forms.

## Limits retained by this experiment

- Housing export: reconstructed error `3.659239781470162e-6` exceeds the frozen
  `2e-6` limit. A separately labeled `1e-5` export is used only for visual review;
  it does not turn the original export check into a pass.
- Organic source precision: staging the small eye at x=4 rejected its ordinary
  loft precision guard. Nearby staging below the head succeeded; final eye
  placement and shape were unchanged. Independent source documents/local asset
  authoring would avoid relying on a shared staging layout, but were not added.
- Assemblies retain intentional overlaps and separate meshes. They do not
  establish a welded head, fused building or inter-part clearance.
- Client mistakes are recorded separately: wrong envelopes/output names,
  checkpoint-root parsing, exact decimal-versus-f32 comparison, and stale IDs
  across regeneration. They are not counted as failed geometry algorithms.

## Repeat a trial

Each driver consumes the existing release binary and refuses existing output
directories. Use fresh paths under ignored `artifacts/local/`:

```sh
python3 scripts/asset_trial_mechanical.py --out artifacts/local/my-housing
python3 scripts/asset_trial_building.py --out artifacts/local/my-wall
python3 scripts/asset_trial_organic.py --out artifacts/local/my-head
```

The mechanical trial intentionally preserves its original failing export gate;
read the report rather than treating an exported review file as acceptance.
The organic driver retains the original same-mesh rejection before the assembly
continuation. Retain assembly manifests alongside native checkpoints.

Verification for the API changes is limited to focused constructor-discovery and
overlap/assembly integration checks. GPU execution, broad workspace suites and
performance measurements are outside this pass.
