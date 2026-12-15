# Independent dimension policies

`mesh.simple_prism_policy(outline, height, *, plane="xy", origin=(0,0,0),
tolerance, volume_tolerance, max_triangles, samples=None)` and
`mesh.rectangular_profile_policy(outer, holes, *, axis, interval, tolerance,
volume_tolerance, max_triangles, samples=None)` return `{"checks": ...,
"export_checks": ...}`. Pass the result as `**policy` to `build`, `revise` or
`patch_source`. Author expectations independently of the live model.

Coordinates, height, interval and `tolerance` are metres; `volume_tolerance`
is an absolute cubic-metre error. These targets already use physical units even
when delivery sets `metres_per_model_unit`. Bounds use the supplied tolerance;
volume uses a separate caller-specified tolerance. No policy scales or increases
these tolerances.

Prisms support either winding of a simple, possibly concave outline. Positive
height follows +Z, -Y, +X in `xy`, `xz`, `yz` respectively, as in
[simple prism panel checks](panel-check.md). Rectangular profiles use
`{"min": [u,v], "max": [u,v]}` rectangles, uppercase extrusion `axis`, and an
increasing two-coordinate `interval`; UV are the remaining XYZ axes in order.
Strictly internal disjoint holes give Euler characteristic `2 - 2*len(holes)`.
Both policies require one component and zero boundary loops, bound triangles,
and retain existing exact panel/profile export correspondence checks.

Signed-volume expectations are positive outward volumes calculated using exact
rational arithmetic on represented input numbers: absolute shoelace area times
height for prisms, outer rectangle area minus holes times interval length for
profiles. Translation does not alter volume. Interval endpoints round inward so
no accepted f64 value exceeds the requested error; construction rejects if those
endpoints cannot enclose the exact volume. In particular zero volume tolerance
requires an exactly representable volume. Bounds preserve the prism helper's
authored placement arithmetic. No live mesh is used to derive expectations.

Explicit `samples` use the [measurement schema](measure.md) and replace defaults;
`{}` disables probes. Rectangular profiles otherwise include axial miss rays
through each hole center only when its represented coordinates lie strictly
inside the hole by more than `tolerance`. These probes supplement exhaustive
surface coverage. Prisms add no automatic probes.

```python
from mesh import simple_prism_policy
policy = simple_prism_policy([(0,0), (2,0), (1,1), (2,2), (0,2)], .5,
                            tolerance=1e-6, volume_tolerance=1e-8,
                            max_triangles=40)
# build(program, out=destination, reference=True, **policy)
```


Use `--dimension-policy target.json` with `python3 -m mesh build`,
`python3 -m mesh revise` or `python3 -m mesh_source_edit patch`. The file
supplies both check dictionaries. The [drawing table](drawings.md) lists
the supported kinds, including [solids between two planes](plane-capped-profiles.md).
For example, this checks a panel extruded 0.02 m, including the entire rectangular opening.

```json
{"kind":"rectangular_profile","axis":"Z","interval":[0,0.02],
 "outer":{"min":[0,0],"max":[0.3,0.2]},
 "holes":[{"min":[0.08,0.06],"max":[0.12,0.1]}],
 "tolerance":0.000001,"volume_tolerance":0.00000001,"max_triangles":200}
```

A later edit can reuse the target with the expected new dimensions. Derive
edits from the original specification and the requested revision independently
of the exported mesh.

### Reuse independent dimensions on later edits

Declare `"dimensions":{"opening":0.04}` inside the target file. In an outer
or hole rectangle, outline, height, origin or extrusion interval, a coordinate
may reference that number, for example `{"parameter":"opening","scale":-0.5,"offset":0.1}`.
This uses binary64 multiplication followed by addition. An unscaled reference
preserves the supplied value, including signed zero. Every declared name must
be used. Tolerances, probes and resource limits stay literal.
For separable reliefs, bindings also apply to each `x`, `y`, `f`, `g` value,
`base` and `bottom`; precision settings remain literal.

A build uses the declared values. When the drawing changes, keep the target
file and pass `--target opening=0.06` with the revision. `--set` changes the
model's own parameter and `--target` changes only the independent check for
that run. They may use different names. A missing target change can therefore
catch a model edit that deviates from the earlier drawing. Python clients use
`mesh.dimension_policy_from_spec(spec, target_values={"opening": 0.06})`.
Keep the authored target alongside the source for this check-only workflow.

### Retain a target in the native checkpoint

With a binary supporting `save_with_dimension_target` and `read_dimension_target`,
pass a declarative descriptor as `dimension_policy=spec` to `mesh.build`,
`mesh.revise` or `mesh.patch_source`. This compiles both native measurement and OBJ
coverage checks and saves the descriptor in the native checkpoint. The descriptor
retains its references; `target_values={"opening": 0.06}` updates only declared
independent dimensions. It never changes tolerances, probes or triangle budgets,
and never reads model parameters to infer target values. Mixing this API with raw
`checks` or `export_checks` rejects.

CLI `--dimension-policy` retains its existing check-only behavior for older binaries.
Add `--retain-target` explicitly to save the descriptor. Later edits use
`--use-saved-target`, plus `--target NAME=VALUE` only when a declared dimension
changes. Reuse requires a saved target whose document identity and
`target_revision` match the loaded input revision, checked before modeling.
A direct edit followed by a normal save can leave an earlier target stale; reuse
rejects that target. Supplying a new descriptor explicitly establishes a new target.
Requested retention/reuse fails if the binary lacks the native commands.

This complete CPU reference example builds a rectangular box, discovers its saved
dimension names, then edits the model and independently declared target in one
invocation. Run from the repository root with the current release binary:

```sh
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/dimension-target-XXXXXX)
cat > "$work/model.json" <<'JSON'
{"parameters":{"length":{"value":2,"min":1,"max":4}},
 "sketches":{"end":{"outer":[[0,0],[{"parameter":"length"},0],[{"parameter":"length"},1],[0,1]]}},
 "solid":{"kind":"extrude","profile":"end","height":1}}
JSON
cat > "$work/target.json" <<'JSON'
{"kind":"simple_prism","dimensions":{"reach":2},
 "outline":[[0,0],[{"parameter":"reach"},0],[{"parameter":"reach"},1],[0,1]],
 "height":1,"tolerance":0.000001,"volume_tolerance":0.000001,"max_triangles":12}
JSON
PYTHONPATH=sdk/python python3 -m mesh build --reference --spec "$work/model.json" \
  --dimension-policy "$work/target.json" --retain-target --verify-reopen --out "$work"
PYTHONPATH=sdk/python python3 -m mesh inspect --reference \
  --source "$work/native.mesh.json" --dimension-target
PYTHONPATH=sdk/python python3 -m mesh revise --reference \
  --source "$work/native.mesh.json" --expect length=2 --set length=3 \
  --use-saved-target --target reach=3 --verify-reopen --out "$work"
```

`inspect --dimension-target` reports `document_id`, `revision`, `target_revision`
and the actual saved descriptor, including `dimensions`; absent targets are null.
It can also show a stale target for diagnosis. Source-edit inspection supports the
same flag: `python3 sdk/python/mesh_source_edit.py inspect --source FILE
--dimension-target --reference`. Edit flags are identical on `mesh_source_edit patch`.
The input target file is unnecessary for subsequent reuse.

The Python edit is likewise one call:

```python
report = mesh.revise(
    "native.mesh.json", {"length": 3}, expected_parameters={"length": 2},
    binary="target/release/mesh-cli", reference=True, out="revision",
    use_saved_target=True, target_values={"reach": 3}, verify=True,
)
```

`mesh.patch_source(..., use_saved_target=True, target_values={...})` supports
guarded source patches with the same rules. All requested native and OBJ checks
must pass before files publish. Verified deliveries reload in a fresh process,
compare the actual stored descriptor and target revision, verify retained program
and OBJ bytes, and include the native target response in
`verification.dimension_target`. Save and export failures or filename collisions
publish no new delivery and leave the input native unchanged. Targets are bounded
to 64 KiB of JSON, 4,096 value nodes and 32 nesting levels; independent dimension
geometry traversal retains its existing tighter bounds. This metadata records an
explicit independent target; it is not a native geometric constraint solver.
