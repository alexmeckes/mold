# Shared controls for a building asset

[building.json](building.json) retains the thirteen local programs and instances
from the [authored local-parts fixture](../local-parts/building.json). Sources stay
in their own local coordinates; the wall retains its door notch, window opening,
and `.24` thickness. The five door sources, physical panel recess, and all door
placements remain fixed.

Two bounded asset parameters control `wall_width` and `wall_height`. A retained
expression graph derives `window_width = wall_width - 3.8`, rail and sill widths,
left and right jamb X positions, cornice width, and cornice socket height. The
window center remains X=1.2 and its opening height remains 1.1. The subtraction is
authored f64 arithmetic: at the baseline it evaluates to `1.2000000000000002`;
clients must not round it to `1.2`.

Explicit bindings update wall program parameters, four trim program widths, two
instance translations, and the wall's `cornice_anchor` socket translation. The
cornice uses an actual `snap` to that socket with its own zero origin socket;
there is no second cornice instance translation binding. Socket following is
therefore checked independently from source regeneration. Translation bindings
retain the existing absolute `1e-5` conversion tolerance.

The driver changes width from 5 to 5.6 and height from 3 to 3.3 in one guarded
asset edit. The wall, window top/bottom, sill, and cornice source meshes change.
Jamb sources remain exact while their instances move, and the snapped cornice
follows the bound wall socket. Other sources and frames remain exact. A private
preview must report these effects without publishing a revision or changing
geometry. Invalid dependency cycles and a width of 3.0 (whose original door notch
falls outside the shortened wall outline) must reject both preview and apply
without publication. Broad parameter bounds deliberately leave geometry validity
to the existing geometry checks; rejection does not relax those checks.

After building the CLI from the workspace root, run once into a fresh ignored
directory:

```sh
python3 scripts/verify_parametric_asset.py --out artifacts/local/parametric-building-reference
```

The driver never builds Rust. It defaults to explicit CPU reference execution;
`--gpu` runs the identical workflow on the actual configured GPU with no fallback.
It records the executor and adapter. Before/after HTML viewers and GLBs retain
physical triangulation, and the report checks closedness, volume, local and world
box endpoints, opening boundary probes, actual socket following, exact source
isolation, one undo/redo pair, and one native reopen followed by the same guarded
edit. Native recovery preserves the parameter definitions, expressions, bindings,
evaluated values, dependency graph, meshes, and resolved assembly exactly.

The baseline compares against the retained *local-parts* baseline in
the existing evidence archive (`artifacts/local-parts/evidence.tar.gz`, archived),
using the unchanged `1e-5` coordinate gate. It also checks original authored
dimensions independently. This workflow does not compare against the older staged
trial. It makes no performance, analytic-surface, weld, union, or all-parts
clearance claim. Optimization remains paused.
