# Vented electrical housing trial

The frozen [brief](brief.json) defines a 120 × 80 × 35 housing base with 3-unit
walls/floor, two rounded vents, a side connector opening, label recess, chamfered
rim and internal mounting pad. Units are millimetres by author convention.

From the workspace root, using the existing release binary:

```sh
python3 scripts/asset_trial_mechanical.py
```

The driver creates a fresh ignored `artifacts/local/asset-trial-mechanical-*`
directory, records runtime discovery and every request/response, and uses explicit
CPU reference execution. It never builds the binary or edits the engine. The
portable [JSONL model](model.jsonl) contains the successful seven-feature precise
stack definition; the driver adds independent geometry checks, native save/reopen
and GLB export. All modeling dependencies use count-checked named roles.

The completed trial has one connected closed mesh and preserves the exact outer
bounds. Independent coordinate witnesses check both rounded vent exits, the
connector exit, recessed label floor, pad height and cavity floor. Exact mesh
reopening passed. No modeling operation was rejected.

The frozen GLB export gate of `2e-6` rejected reconstructed world error
`3.659239781470162e-6`. This trial therefore has a partial result, with successful
geometry and native recovery but failed original export acceptance. A separate
visual-only export at explicit `1e-5` is available for review; it does not satisfy
or replace the original gate. The driver can resume that diagnostic from the
saved checkpoint with `--resume PATH --visual-export` without rerunning geometry.
The trial also records a script-side native-root parsing error corrected from
`content` to `payload.content`; that error was not a kernel rejection.

[The compact report](report.json) names the exact disposable evidence directory,
binary hash and checks. The asset is a housing base without a lid, fasteners or
connector hardware. Rounded boundaries and fillets are sampled polygons. GPU,
material/UV appearance, manufacturing suitability and electrical certification
were not evaluated. A single successful topology-planned composition does not
establish arbitrary detail insertion or general Boolean support.
