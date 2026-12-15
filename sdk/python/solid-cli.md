# Build and revise sketch solids from JSON

[`mesh_solid_cli.py`](mesh_solid_cli.py) runs the existing
[`SolidProgram` API](solids.md) against an existing release binary. It accepts a
generic JSON spec for one extrusion, revolution or loft. Native files retain
editable parameters; revision loads that file directly without reconstructing
the sketch. Run from the workspace root. `--reference` explicitly selects CPU
reference execution; the default is GPU. `--binary PATH` overrides the checkout's
`target/release/mesh-cli`. No build or network access occurs.

For a fused box union, regular faceted sections, changing rectangular sections,
or a rectangular profile with holes, start with [`draw` and `edit-dimension`](README.md#draw-and-edit-named-dimensions).
That route declares geometry once, retains named dimension bounds and independent
volume/bounds/surface checks, and always verifies the fresh-process export.
The `build` sketch format below is useful for other extrusion, revolution and loft work.

This complete example creates a fresh task folder, then keeps its JSON input,
original outputs and revised outputs together:

```sh
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/solid-cli-XXXXXX)
cat > "$work/spec.json" <<'JSON'
{
  "parameters": {
    "width": {"value": 0.12, "min": 0.10, "max": 0.16},
    "thickness": {"value": 0.006, "min": 0.003, "max": 0.01}
  },
  "sketches": {
    "outline": {
      "outer": {"kind": "rounded_rectangle", "size": [{"parameter": "width"}, 0.08], "radius": 0.008},
      "holes": {"opening": {"kind": "slot", "length": 0.04, "width": 0.012}}
    }
  },
  "solid": {"kind": "extrude", "profile": "outline", "height": {"parameter": "thickness"},
            "plane": {"kind": "xz", "origin": [0, 0, 0.04]}}
}
JSON
python3 sdk/python/mesh_solid_cli.py build --reference --spec "$work/spec.json" --out "$work" --verify-reopen
python3 sdk/python/mesh_solid_cli.py inspect --reference --source "$work/native.mesh.json"
python3 sdk/python/mesh_solid_cli.py revise --reference --source "$work/native.mesh.json" --expect width=0.12 --expect thickness=0.006 --set width=0.14 --set thickness=0.008 --out "$work" --verify-reopen
```

`build` writes `native.mesh.json` and `model.obj`; `revise` writes
`revised-native.mesh.json` and `revised.obj`, leaving the original source intact.
Use `--set NAME=VALUE` or `--set NAME VALUE`, repeating `--set` for each parameter.
Use optional `--expect NAME=VALUE` or `--expect NAME VALUE` to require the
loaded original parameter values before any modeling mutation. Repeat it for
multiple guards; a guard can also protect a parameter you leave unchanged.
Unknown names and mismatches reject before creating output, with expected and
actual values in the error. Guards run with or without `--verify-reopen`.
The Python equivalent is `revise(source, {"width": .14},
expected_parameters={"width": .12}, binary="target/release/mesh-cli",
reference=True, out=fresh_directory, verify=True)`. Verified edit receipts retain
matched old values in `edit_receipt.expected_parameters`.

Parameter updates and expectations reject booleans, nonfinite numbers and
integers that cannot be represented exactly as native f64. CLI parsing checks
integer-valued literals before float conversion can hide rounding and rejects
nonzero literals that underflow to zero. Comparisons use numeric equality with
an explicit signed-zero check (`-0.0` differs from `0.0`); no tolerance is added.
Ordinary finite decimal literals retain normal Python/f64 representation.

The OBJ contains actual kernel triangles in metres. Author metre dimensions by
default; for millimetre model coordinates pass `--metres-per-model-unit .001`
on both build and revision. Native files retain their original model units.

`--out .` supports a current task folder with unrelated files. The directory's
parent must exist; the output directory itself can be new or existing. Existing
deliverables, including symlinks, are never overwritten. Both files are staged
before exclusive publication; failures clean up staged files and any newly
published member of the pair. Existing unrelated files remain untouched. To
produce another revision, choose a different directory or move existing revised
deliverables yourself. Nothing is silently renamed or history-retired.

`build --spec -` reads stdin; omitting `--spec` does the same. Commands emit one
JSON report on stdout or one JSON error on stderr with exit status 1. `inspect`
reports parameter values/bounds, document identity, revision, backend and mesh
measurements, including boundary-loop count and Euler characteristic. Bounds use
native model units; signed volume uses cubed model units, identified in `mesh_units`. Output
reports include absolute file paths and the OBJ's metre scale.
`--verify-reopen` additionally loads the staged native in a fresh process with
the same executor, checks its document identity/revision and compares independently
exported OBJ bytes. It reports the export SHA-256 and selected backend.

Specs have exactly `sketches`, `solid`, and optional `parameters` fields. Each
named parameter requires `value`, `min` and `max`. Scalars accept numbers or the
native reference `{"parameter":"width","scale":0.5,"offset":0.002}`; omitted
scale/offset mean 1/0. Arithmetic remains native f64 until checked lowering into
ordinary f32 geometry. Unknown fields, duplicate JSON keys and non-finite values
reject; native geometry, topology and parameter bounds remain unchanged.

Each named sketch has `outer` and optional `holes`, a mapping from native hole
names to shapes. Shapes use the existing SDK defaults:

| Shape `kind` | Fields |
| --- | --- |
| `polygon` | `points` (or use a bare array of `[u,v]` points) |
| `rectangle` | `size`, optional `center=[0,0]` |
| `circle` | `radius`, optional `center=[0,0]`, `segments=32` |
| `rounded_rectangle` | `size`, `radius`, optional `center=[0,0]`, `segments=4` per corner |
| `slot` | `length`, `width`, optional `center=[0,0]`, `segments=8` per semicircle |
| `regular_polygon` | `radius`, optional `sides=6`, `center=[0,0]`, `rotation_degrees=0` |

`solid.name` defaults to `body`. Choose one constructor:

| `solid.kind` | Fields and conventions |
| --- | --- |
| `extrude` | `profile`, `height`, optional `plane`; positive height follows the plane normal |
| `revolve` | `profile`, optional `angle_degrees=360`, `segments=32`; sketch `(u,v)` means `(radius,world_z)`, rotating +X toward +Y about world +Z |
| `loft` | `sections`, optional `material=0`; ordered sections name a `profile`, optional `plane` and `seam_offsets` |

Planes default to `{"kind":"xy","origin":[0,0,0]}`. `xz` maps u to +X and v to
+Z, with normal -Y; `yz` maps u to +Y and v to +Z, with normal +X. A fixed arbitrary
basis uses `{"kind":"frame","origin":[0,0,0],"axis_u":[0.6,0.8,0],"axis_v":[0,0,1]}`.
Origins accept Scalar references. Axes must be finite fixed orthonormal vectors
within the existing native frame bound; skew, scaled or dynamic axes reject.

For a loft, a `solid` can be
`{"kind":"loft","sections":[{"profile":"base"},{"profile":"tip","plane":{"origin":[0,0,{"parameter":"rise"}]}}]}`.
Declare both named sketches and the `rise` parameter in the same spec. Corresponding
loops need identical corner counts and matching ordered hole names. Revolve
supports a single-boundary radial section; define a bore with inner radial edges,
not sketch holes. Sampled curves, plane handedness, output roles and all other
limits follow [the underlying solid API](solids.md). No task-specific presets,
implicit resampling, snapping, repair or fallback are supplied.

Run `python3 scripts/test_mesh_solid_cli.py` for focused checks against the
existing release using explicit CPU reference execution. Results go to a fresh
ignored `artifacts/local/solid-cli-test-*` directory; no GPU validation is implied.

Both write commands preserve full native history. They use compact JSON when the binary advertises it and formatted JSON on earlier binaries. The result reports `checkpoint_encoding`; the same 64 MiB file bound applies.

Pass `--checks measurements.json` to check bounds, topology, volume or physical probes before publishing. [Measurement specification](measure.md)

Use `--dimension-policy FILE --retain-target` to check an independent declarative
target and retain it in the native checkpoint. Discover its names with
`inspect --dimension-target`; later revisions can use
`--use-saved-target --target NAME=VALUE` together with their model `--set` and
`--expect` controls. The target must belong to the loaded revision. Without
`--retain-target`, `--dimension-policy` keeps its earlier check-only behavior.
[Independent targets and complete example](dimension-policy.md#retain-a-target-in-the-native-checkpoint)

For fused axis-aligned boxes, supply `--export-checks FILE` with a numeric `box_union` target in metres. [Box union checks](box-check.md)
