# Bounded creature-head trial

This trial freezes a head 2 units wide and 2 units tall, depth 1.4 before sculpting,
with a short forward muzzle and two raised eye shells. The script writes its full
brief before issuing requests. A closed sixteen-sample loft is shaped by a replayable
grab stroke, then one enclosed-volume relaxation, then separate eye lofts. Targets
are count-checked spatial queries; generated entity IDs are never construction inputs.

Run from the repository root with the existing binary and a fresh output directory:

```sh
python3 scripts/asset_trial_organic.py --out artifacts/local/asset-trial-organic-new
```

The driver uses the public Python JSONL SDK and explicit CPU reference execution.
It retains every request/response, schemas, stage programs and meshes, frozen brief,
binary hash, final native checkpoint, HTML viewer, OBJ and colored GLB. Independent
checks measure source dimensions, muzzle movement, pinned end rings, symmetry,
volume preservation and exact native reopening. Read `report.json` for accepted and
rejected stages; a rejected step stops composition without changing controls.

Same-mesh eye construction rejects on geometric intersection. The driver preserves
and exports the head-only partial, then builds one reusable eye below the head as
an alternate assembly source. Three rigid instances place the head and eyes at the
unchanged brief coordinates. `creature-assembled.glb` and `creature-assembled.html`
show that assembly; `assembly-source.native.json` plus `creature.assembly.json`
retain its editable construction and separate manifest. This is intentional part
overlap, not welded facial topology or a single closed union. The delivered cage
is coarse sampled geometry, with no analytic surface, GPU, performance, automatic
retopology or finished character claim. See the [trial record](TRIAL.md).
