# Bounded wall, door and window trial

The frozen [brief](brief.json), [program](program.json) and [assembly](assembly.json)
describe a 5 m wide wall with a doorway, window aperture, recessed door panel,
handle, jambs, mullion, projecting sill and cornice. Native `wall_height` changes
from 3 m to 3.3 m. The program uses 19 named constructor/detail actions and
count-checked semantic targets; the assembly contains 13 named parts.

Run from the workspace root with an existing binary and a fresh output directory:

```sh
python3 scripts/asset_trial_building.py --out artifacts/local/asset-trial-building-NEW
```

The driver explicitly uses the CPU reference executor and performs no build.
Open `baseline-assembled.html` or `taller-assembled.html`; corresponding GLBs are
exported with materials. Native checkpoints retain the program, while the
assembly manifest remains separate. Source viewers show staged parts.

The [recorded result](result.json) points to the exact local report and
attempt index. The unchanged binary hash is recorded there. The baseline wall
has 24 vertices, 36 edges and 14 logical faces, with closed oriented topology and
volume 2.779199977 m³ versus authored 2.7792 m³. At 3.3 m height its volume is
3.139199912 m³ versus authored 3.1392 m³. Independent checks cover wall bounds,
door/window wall-opening probes, the 25 mm door recess, closed positive-volume
parts, the cornice following height, and sill endpoint positions within the
frozen 0.00001 m position tolerance. One baseline native reopen followed by the
same height edit reproduces the taller source mesh exactly.

Every rejection remains in the local attempt index: unsupported focused
discovery names; a client hole-field spelling error; an assumed extrusion
`faces` role; intersecting trim authored directly into a mesh; and an assumed
`set_material` output selection. The accepted workaround stages independent
parts and restores their original authored placements through assembly. It uses
`game/set_colors` to retain count-checked wall/door face selections. No geometry
guard or tolerance changed. The discovery metadata fix is separate from the
original-binary asset evidence.

Separate trim solids intentionally overlap in the assembled asset. This is not a
fused structural wall or an all-parts clearance certificate. The window has no
glass pane. GPU execution, exhaustive history checks and performance comparisons
were not run; optimization remains paused.
