# Stylized tree controls

[`environment_tree_controls.py`](../scripts/environment_tree_controls.py) composes
existing capped `multi_sweep`, triangulation and transform operations. It does not
add a Rust tree operation or alter the retained
[`environment_tree.py`](../scripts/environment_tree.py) recipe. Units are metres,
Z up. Branch/crown and root/trunk junctions deliberately overlap separate meshes;
this does not create fused watertight botanical junctions.

```sh
python3 scripts/environment_tree_controls.py --schema
python3 scripts/environment_tree_controls.py --controls '{"height":7,"branch_spread":1,"crown_width":0.75,"crown_height":1.2,"seed":17}' --namespace tall --source-slot 48
python3 -m unittest discover -s scripts -p test_environment_tree_controls.py
```

The frozen `Controls` dataclass accepts `height` (3.5–8), `trunk_taper`
(0.12–0.5, tip/base radius ratio), `branch_spread` (0.7–2.4, horizontal branch-tip
reach), `crown_width` (0.65–1.6, main crown radial profile scale), `crown_height`
(0.55–1.3, main crown half-height), and integer `seed` (0–2147483647).
The default height is 5.4. Height is the authored central crown top above the
root anchor. These are stylized shape controls rather than botanical measurements.
Unknown controls, booleans, nonfinite values and out-of-range values reject.

`recipe(controls=None, *, namespace='tree', source_slot=40, base=(0,0,0),
**overrides)` returns `steps`, `parts`, `instances`, `materials`, `controls`,
`controls_schema`, `checks`, and `notes`. Names use the validated identifier
namespace. Each tree uses eight unique parts, 24 program steps and 15 instances:
a trunk, three curved branches, one reusable four-instance root, and three
reusable crown meshes. Three trees consume 72 of the native program's 128-step
budget. Callers must budget their remaining geometry and assign disjoint staging
slots. The recipe does not reserve slots globally.

Every source is first constructed at the free local origin, triangulated with
count-checked named output targets, then translated to
`[16*(source_slot+part_index),0,0]`. Its part pivot removes that staging offset.
Construct all trees before a cottage source occupies the origin. `base` translates
only assembly instances and defaults explicitly to the origin. The local shape and
source geometry do not change with root placement or namespace. Seed variation
changes trunk lean, branch direction/reach and crown rotation; the same controls
and seed reproduce the same recipe.

`checks.root_anchor` and `ground_anchor` give the world placement;
`support_points` gives four local root tip centerline points at Z=0.
`support_footprint` contains their local XY polygon and
`root_footprint_radius` is 0.8. These are support sampling inputs, not a contact or
collision certificate: the capped root tube has finite thickness around its
centerline. Terrain placement should use native support inspection. `height` is
local to the anchor; `trunk_points`, `junctions` and `crown_sites` retain authored
local connection data. Each branch starts on the trunk's cubic centerline and its
crown surrounds its tip, so height and crown controls regenerate connected visual
relationships together. Expected part/step/instance counts are also reported.

Useful distinct bounded variants are the default spreading tree; the tall example
above; and `{"height":4.2,"branch_spread":2.2,"crown_width":1.4,
"crown_height":0.65,"seed":42}` for a low broad tree. Tests independently check
height, taper, branch reach, crown attachment, placement, staging, repeatability,
seed geometry changes and rejection behavior. These Python tests are authored
coordinate checks; CPU or GPU native publication claims require the corresponding
recorded integration report.
