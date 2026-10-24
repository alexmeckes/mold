# Modeling composition workflow evidence

This is the successful `2026-10-24` explicit-reference / actual Metal run copied
from `artifacts/local/modeling-composition-final2-20261024` after its driver passed.
The actual adapter was Apple M5 Pro. The executed command was:

```sh
python3 scripts/verify_modeling_composition.py --out artifacts/local/modeling-composition-final2-20261024
```

Choose a **fresh** ignored output directory when reproducing; the driver refuses
an existing directory. Do not run a recorded driver over this retained evidence.
The driver does not build the CLI or fall back to another executor.

The editable program constructs a compact planar sheet, authors one shared T
junction and one right-angle turn with curved wall sections and three smooth leaf
taper envelopes, forms a centered authored-direction shell, rotates and bends it,
and performs one finite subdivision followed by explicit smooth shading.

| Stage | Vertices | Edges | Quads | Boundary edges |
| --- | ---: | ---: | ---: | ---: |
| Source | 169 | 312 | 144 | 48 |
| Detail | 444 | 862 | 419 | 48 |
| Directional shell | 888 | 1772 | 886 | 0 |
| Upright / bend | 888 | 1772 | 886 | 0 |
| Subdivision | 3,546 | 7,088 | 3,544 | 0 |

Independent checks include oriented shared-edge incidence, connected floor and
whole mesh, Euler characteristics, physical wall samples, leaf-local Hermite
depths, 44 exact retained source faces and their fields, twelve regular valence-four
interior end controls, exact represented skin translations and the expected shell
volume `25 × 0.0625 = 1.5625`, the cylindrical bend equations, and subdivision
count equations. Thickness is paired separation along `[0,0,1]` before rotation;
it is **not** local normal thickness. The two executors produced identical mesh
snapshots and identical GLB bytes at all six stages. Shell and final-stage runs
also passed private preview/discard, actual depth regeneration, replay, atomic
rejection, undo/redo and native checkpoint continuation.

`summary.json` records the executed binary, driver and fixture SHA256 hashes;
`source-sha256.json` records the driver/helper sources and pinned build inputs.
`executed-driver.py` and `program.jsonl` preserve the exact executed primary
sources. The driver copy is a provenance artifact; run its tracked counterpart in
`scripts/` to resolve its repository helper imports. The native/protocol records
contain the actual invocation paths.

Both executor directories retain per-stage mesh and protocol JSON plus baseline
native checkpoints and regenerated meshes where applicable, compressed with an
empty gzip filename and `mtime=0`. GPU directories retain the GLBs and interactive
viewers; reference GLB bytes were identical and their hashes are retained in
`exports-sha256.json`. `files-sha256.json` covers every retained file except itself.

Open [the final GPU viewer](gpu/subdivision/viewer.html) or
[the detail viewer](gpu/detail/viewer.html). Root validation and fixed-view review
are retained separately under [GLB validation](../checks/glb/) and
[visual review](../review/). Finite subdivision still exhibits shoulder/end
pinching. These artifacts do not establish analytic continuity, arbitrary network
support, cross-backend portability or a performance improvement.

The root task may subsequently rebuild the CLI to refresh two missing discovery
role descriptions. This run's exact binary hash remains the one in `summary.json`;
any final metadata-refresh comparison is separate evidence.
