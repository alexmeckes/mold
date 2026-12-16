# Model a mesh from Python

## Install and quick start

Install the packaged SDK in editable mode from the repository root (zero required third-party dependencies; install `[visual]` for optional `numpy`/`Pillow` visual review):

```sh
pip install -e sdk/python
# Optional visual review extras:
pip install -e "sdk/python[visual]"
```

Import the curated `geometry_kernel` package (legacy `import mesh` and `import mesh_kernel` remain supported):

```python
import geometry_kernel as gk

with gk.open_client(reference=True) as client:
    doc = gk.ProgramDocument(client)
    part = gk.extrude(gk.Rectangle((0.2, 0.1)), 0.05)
    doc.build(part, detail="compact")
```

Launch the native MCP stdio server with `mesh-cli mcp` (add `--reference` for explicit CPU reference execution):

```sh
mesh-cli mcp
mesh-cli mcp --reference
```

From Python, `gk.mcp_stdio_command(reference=True)` returns the cross-platform `argv` list using `gk.find_binary()`. Installing the package also exposes the `geometry-sdk` CLI entry point (`python -m geometry_kernel`).

## Revise existing parts

Read one file or a folder with `mesh.describe_edits`. It lists each control's
value and the axes, vertices and groups that use it. Change controls by name
or move a count-checked region. File keys omit `.native.json` or `.mesh.json`.
To locate a control by its affected coordinates, [print the bindings](edit-files.md#find-the-controls-first).

```python
import mesh
opts = dict(binary="./mesh-cli", reference=True)
info = mesh.describe_edits("parts", detail="compact", limit=256, **opts)
for key, part in info.items():
    print(key, part["controls"] or part["levels"])
mesh.edit_files("parts", "revised", {
    "stand": {"width": 3.0},
    "trim": [{"where": {"z": 1}, "count": 4, "remember": "lip", "delta": {"z": .15}}],
}, expected=info, **opts)
```

To work on those vertices again, use `{"group":"lip","count":4,"to":{"z":1.3}}`
in the next list of moves. See [file edits](edit-files.md) for a runnable
example, command line equivalents and source guards.

## Start a new part

Run `PYTHONPATH=sdk/python python3 -m mesh help-surface` or call `mesh.help_surface()`
for offline examples. To raise the top of an editable box in an ordinary
`ProgramDocument` named `doc`, use its four-vertex top row.

```python
import mesh
doc.build(mesh.editable_box(2, 3, 1))
doc.surface().vertices("row_1", count=4).shift(z=.1).apply()
```

See [solids with named dimensions](editable.md) for all three builders.
Use `mesh.editable_prism(points, height)` for a counterclockwise XY outline or
`mesh.editable_loft(rows, sides=8)` for ascending `(z, center_x, center_y, radius)`
rings. For an existing file, [inspect groups and revise the surface](surface-edit.md)
with `python3 -m mesh inspect --source box.json --surface body --reference`
and `mesh.revise_surface`. Use `parameters=` to change a shared control or
`edit=` to adjust selected vertices.

For an editable enclosure, start with [housing intents](intent.md). For a
multi-part assembly, use [centered and flush parts](layouts.md#center-and-attach-parts).
For a custom shape, use [indexed surfaces](indexed.md) or [profiles](profiles.md).
The [edit trials](advice.md) test candidate faces and bevel widths in the kernel.
The [visual review](visual-review.md) compares a prepared candidate to its
published base before the agent decides whether to commit it.

Run from the workspace root with an existing `target/release/mesh-cli` and
`PYTHONPATH=sdk/python`. The SDK uses Python's standard library and a matching `mesh-cli` executable.
Production geometry checks execute in Rust, including standalone OBJ and handoff
checks. Set `MESH_GEOMETRY_BINARY` for checks outside an active `Client` when the
binary is not adjacent to the SDK or in the repository release directory. See the
[Rust verification boundary](../../docs/rust-geometry-checks.md).
For a standalone folder, use `PYTHONPATH=sdk` and `binary="./mesh-cli"`.

`client.inspect()` keeps the full ordinary snapshot. Use
`client.inspect(detail="compact")` for stored counts, editable controls and current
identity without a mesh download or file I/O; its shape is identical to compact
`load`. `client.identity()` returns exactly `{document_id, revision}` as a detached
mapping, retaining authoritative responses such as compact load without another
request. If unknown, or with `refresh=True`, it reads compact status. Existing
callers do not acquire a new protocol dependency. Guarded reads still require
explicit values:

```python
snapshot = client.identity()
program = client.call({"command": "inspect_program",
                       "expected_document_id": snapshot["document_id"],
                       "expected_revision": snapshot["revision"], "detail": "full"})
```

Use `client.apply(commands, detail="compact")` or
`ProgramDocument(client).build(program, detail="compact")` when you need the native
bounded receipt rather than every generated ID and provenance entry. Omitted/full
detail keeps the existing complete response. Compact apply uses the compact commit
receipt shape and `difference: null`: it takes no source snapshot solely to report
a difference. Detail does not change command/request identity or replay; read
`current_revision` for live state and `receipt.revision` for the original commit.
`ProgramDocument.set_parameters(**values)` remains a model-parameter method; a
parameter named `detail` is still forwarded as a parameter. For a compact parameter
edit, use `ProgramDocument(client).set_parameter_values(values, detail="compact")`.
The mapping keeps authored control names separate from receipt options.

`client.document_id` is the observed ordinary identity or `None` while unknown,
in another session mode, or awaiting recovery. A sent load/import/session switch
invalidates cached identity until an authoritative response arrives. After a
timeout, call `recover()` before reading identity or sending another request;
recovered responses update the same cache. Precise/asset IDs and old replay receipt
revisions never establish ordinary identity. Wrong document/revision guards remain
kernel rejections; the SDK does not fill missing fields in raw requests.

For local-part assemblies, `Assembly.open(client, path)` reads compact status
and retains the native edit history. Use `inspect_part_program` to find a
part's named controls and resources, `inspect_part_path` for local f64
stations, and `save_compact` for a full-history checkpoint. The
[assembly example](layouts.md) shows the identity and revision guards.

Use `mesh.derive_quality_lod(client, options, expected_revision=revision)` for the
read-only Rust repair and LOD pipeline. Pass the native options from
`describe_command` for `derive_quality_lod`; the returned `result.accepted` and
`result.status` are Rust decisions. The helper forwards explicit options and
preserves the source revision without publishing the derived mesh.

Use `mesh.export_quality_lod(client, path, options, expected_revision=revision)`
with native `options={"pipeline": pipeline_options, "export": {}}` to derive,
accept, check and write a GLB in Rust. Discover the current options with
`describe_command` for `export_quality_lod`. Rust returns `exported`, `path`,
`bytes_written` and `result={pipeline, export_check, export_fidelity, export_failures, ready}`; a rejected gate writes
no file. The helper preserves u64 revisions and forwards explicit options without
retrying or performing file IO. The source document remains unchanged. Parent
output directories must already exist. The [frozen export driver](../../scripts/review_quality_lod_export.py)
checks the two original assets and independently verifies the actual saved GLB.
The SDK requires `export_fidelity.passed is True` for an exported response; Rust
owns exact candidate-to-encoded position, normal, generated per-material tangent
vec4, UV and color comparisons, tangent compatibility markers, authored PBR
factors/alpha semantics and exact texture URI references/UV sets, material assignments and owned scene structure. A pipeline rejection returns
`export_fidelity: null`. Tangent expectations share the encoder's MikkTSpace reference algorithm and actual
BIN values are decoded independently: this checks serialization fidelity, not an
independent certification of the algorithm. The default external-reference mode
excludes texture pixels and packaging. Rust checks texture descriptor/source-image mappings, URIs and `texCoord`,
rejecting added sampler/transform/render properties; the guarded route still
rejects external image URIs. Pass optional `texture_files={"authored.png": "local.png"}`
to embed explicit local static PNGs. This mode validates PNGs and checks exact
compressed bytes and owned packaging, without certifying texture appearance. See the
[export contract](../../docs/quality-lod-export.md) for material and alpha semantics.

Use `mesh.verify_quality_lod_export(client, path, options, expected_revision=revision,
texture_files=texture_files)` to check an existing saved GLB against a freshly
derived accepted candidate. Omit `texture_files` when no explicit PNG inputs are
needed. Discover `verify_quality_lod_export` with `describe_command`; options are
the same native `{pipeline, export}` dictionary as export. Rust checks actual
file bytes, geometry, exact candidate attributes and explicit embedded image
contents without writing files or document state. Inspect outer and nested
`verified`; a quality rejection has null export checks. The helper validates
strict transport invariants, preserves u64 revisions and performs no file IO or
automatic resubmission. This certifies current source/options/input correspondence,
not historical provenance or visual appearance. Generic `verify_export` remains
geometry-only. See the [saved-file contract](../../docs/quality-lod-export.md#verify-an-existing-quality-glb)
and [review driver](../../scripts/review_saved_quality_export.py).

Use `mesh.assess_uv_quality(client, selection, options, expected_revision=revision)`
for [explicit Rust UV policies](../../docs/uv-quality.md). The helper returns the
authoritative read-only report, including normal policy failures. Within a prepared
edit, call `mesh.require_uv_quality` with `token=preview.token` and
`expected_revision=preview.result["base_revision"]` before `preview.commit()`.
A failure raises an exception carrying the assessment. To require the same
limits on the complete final LOD, pass the UV options as `options["uv_quality"]` to
`export_quality_lod` or `verify_quality_lod_export`. Both return the assessment in
`result["uv_quality"]` when the geometry pipeline accepts the candidate.

Use [`mesh.assess_mesh_quality`](mesh-quality.md) to evaluate explicit triangle
shape, angle and sampled surface-fidelity limits at a pinned revision. It returns
the chosen policy and measured evidence without editing or publishing the mesh.

[`mesh.require_attribute_preservation`](attribute-preservation.md) checks exact
protected UV/color/material/shading classes and seam/crease geometry. Pass a
prepared token to audit the actual unpublished candidate before committing it.

Failed native program requests raise `mesh_kernel.KernelError`. Its message
includes a bounded summary of the failed step and nested diagnostic causes;
`error.response["diagnostic"]` retains the full structured rejection for inspection.

## Choose a construction from the drawing

Discover supported drawing shapes and edits with `python3 -m mesh describe-drawing`.
Pass a kind, for example `python3 -m mesh describe-drawing simple_prism`, for
accepted fields, coordinates, a runnable JSON example and verified delivery
instructions. Python callers can use `mesh.describe_drawing(kind=None)`.
[Drawing discovery and construction](drawings.md)

| What the drawing gives you | Build | Local edit |
| --- | --- | --- |
| Fused axis-aligned boxes (`box_union`) | [`draw`: declare the boxes once](#draw-and-edit-named-dimensions) | `edit-dimension` for a named value, or [`edit-box-faces` for literal planes](boxes.md#edit-several-literal-box-planes) |
| Stock with axis-aligned through openings, blind pockets or cavities | [`draw` with `box_difference`](boxes.md#cut-boxes-from-stock) | [`edit-box-faces` for literal stock or cutter planes](boxes.md#edit-several-literal-box-planes), or `edit-dimension` for a bound extent |
| Changing rectangular sections (`rectangular_sections`) | [`draw` with world-axis stations](drawings.md#rectangular-sections) | `edit-dimension` for a named value; `edit-section-dimension` for a literal station or rectangle bound |
| Regular polygon sections (`faceted_sections`) | [`draw` with ordered sections](drawings.md) | `edit-dimension` for a named station, radius or center coordinate |
| Rectangular profile with holes (`rectangular_profile`) | [`draw` with outer/hole rectangles](drawings.md) | `edit-dimension` for a named profile coordinate or extrusion endpoint |
| XY footprint with flat or tilted caps and optional polygon holes | [`draw` with `plane_capped_profile`](plane-capped-profiles.md) retains the footprint and both plane equations | `edit-profile-corner` moves one outer or hole corner on both caps |
| Top height is a base plus independent piecewise-linear X and Y contributions | `draw` with a [separable height grid](reliefs.md) | `edit-height-knot` for one literal contribution, or `revise` for a named parameter |
| Closed custom indexed polygon cage | [`indexed_cage` drawing](drawings.md#authored-indexed-cages) retains full target checks | `edit-dimension`, `move-indexed-region(s)` or `transform-indexed-region` |
| Extreme XYZ points of a convex solid | [`build-convex`](convex-solids.md) derives and checks the planar faces | `move-indexed-region --require-convex` |
| Ordered planar outline and extrusion height | [`draw` with a polygon prism](#draw-and-edit-a-polygon-prism) | `edit-prism-corner` |
| Arbitrary closed polygon cage with known faces, or explicit per-node heights | [`build_indexed_solid` or `height_grid_solid`](indexed-build.md) | [Counted moves and transforms](#move-a-retained-indexed-cage-region) |

To check exported triangle contacts independently, use
`python3 -m mesh check-intersections --obj MODEL.obj` or
`mesh.check_self_intersections(path)`. See [exported triangle contact checks](intersections.md)
for the bounded scope, report and optional delivery gate.

To measure a wall, gap or through-hole, use `python3 -m mesh check-intervals`
on the exported OBJ. A drawing can also retain the expected material intervals
and check them again after an edit. [Material interval queries](material-intervals.md)

For delivery into your current project folder, pass `--out .` to `draw` and
its guarded edit commands. The build writes `native.mesh.json`, `model.obj`
and `original-receipt.json` there. A revision writes `revised-native.mesh.json`,
`revised.obj` and `revised-receipt.json`. Existing destination filenames cause
the command to fail. Other project files can share the folder.

## Check a delivered original or revision

```sh
PYTHONPATH=sdk/python python3 -m mesh check-receipt --receipt ORIGINAL/original-receipt.json
PYTHONPATH=sdk/python python3 -m mesh check-receipt --receipt EDITED/revised-receipt.json
```

`mesh.check_delivery_receipt(path)` provides the same read-only check. It hashes
the exact native/OBJ siblings and summarizes recorded checks, topology, edit
locality when provided, and fresh-process reopen evidence. It makes no engine
calls or new geometry assessment. Success means matching the supplied unsigned
record; it does not authenticate the receipt or perform a new native reopen.
Missing files, unsupported or inconsistent evidence fail; changed bytes produce
`ok: false` and a nonzero CLI exit. See [delivery receipts](delivery.md#check-an-existing-receipt).

To inspect what actually changed between two ordinary native programs, use
`python3 -m mesh compare-revisions --before ORIGINAL/native.mesh.json --after
EDITED/revised-native.mesh.json --binary target/release/mesh-cli --reference`.
Python callers use `mesh.compare_revisions(before, after, binary=..., reference=True)`.
The [revision comparison guide](revision-compare.md) covers exact retained fields,
stale drawing targets, bounded reports and physical verification limits.

## Draw and edit named dimensions

For fused boxes, declare their geometry once in a `box_union` drawing.
Save this generic two-box example as `boxes.json`; coordinates are metres.
The explicit parameter range keeps all coordinate planes ordered.

```json
{
  "drawing": {
    "kind": "box_union", "dimensions": {"height": 0.3},
    "boxes": [
      {"min": [0,0,0], "max": [0.6,0.4,0.2]},
      {"min": [0.2,0.1,0.1], "max": [0.4,0.3,{"parameter":"height"}]}
    ],
    "grid_panels": true,
    "tolerance": 0.000001, "volume_tolerance": 0.0000001,
    "max_triangles": 200
  },
  "parameter_bounds": {"height": {"min": 0.25, "max": 0.45}}
}
```

Use fresh `ORIGINAL` and `EDITED` output directories:

```sh
export PYTHONPATH=sdk/python
python3 -m mesh draw --spec boxes.json --out ORIGINAL --binary target/release/mesh-cli --reference
python3 -m mesh edit-dimension --source ORIGINAL/native.mesh.json --name height --expect 0.3 --to 0.35 --out EDITED --binary target/release/mesh-cli --reference
```

`draw` compiles one drawing into editable source and a retained independent
physical target. `edit-dimension` guards the old value, updates that named
source parameter and target dimension, and preserves other retained source
fields and quality settings. Independent target calculations check volume,
bounds and topology; `grid_panels: true` additionally checks the entire exposed
grid-panel surface. Both deliveries verify a fresh native reopen and deliver
that process's byte-checked OBJ, with checks and hashes in a receipt.
The target compiler is separate from construction; both consume the same drawing,
so review that drawing for the intended shape. See [drawing kinds and limits](drawings.md)
and [separately authored targets](dimension-policy.md).

Guarded drawing edits already record exact target field changes in
`edit_receipt.drawing_changes` when the original has a current saved drawing.
`check-receipt` exposes this as `recorded_edit_locality.drawing_changes`.
The record includes before/after digests, exact change counts and up to eight
field changes; missing evidence is not proof of no change. Use
[`compare-revisions`](revision-compare.md) to independently reopen both sources.

## Draw a sampled relief or convex solid

For example, save this relief drawing as `drawing.json`:

```json
{"kind":"separable_height_grid","x":[0,1,2],"y":[0,1],"f":[0,0.2,0],"g":[0,0.1],"base":0.5,"bottom":0,"tolerance":0.00001,"volume_tolerance":0.00001,"max_triangles":80}
```

```sh
export PYTHONPATH=sdk/python
python3 -m mesh draw --spec drawing.json --out ORIGINAL --binary target/release/mesh-cli --reference
python3 -m mesh edit-height-knot --source ORIGINAL/native.mesh.json --axis x --station 1 --expect .2 --to .3 --out EDITED --binary target/release/mesh-cli --reference
```

Each delivery checks the reopened surface against every drawn cell, wall and
floor panel and checks its volume against the continuous drawing. The revision
updates the original knot at its exact authored station.

For a convex solid, save an array of extreme XYZ points as `points.json`.
Use fresh output directories for each delivery.

```sh
python3 -m mesh build-convex --points points.json --tolerance 1e-6 --max-triangles 128 --out ORIGINAL --binary target/release/mesh-cli --reference
```

The constructor retains the authored points and checks every supporting face.
For a later edit, add `--require-convex` to the counted region command below
to certify the original and the revised cage. Both constructors deliver the
editable native file, triangular OBJ and a verification receipt.

## Check a kernel or Blender handoff

Use [`mesh.check_handoff(directory, specification)`](handoff.md) to audit an
explicit OBJ in metres against caller-authored expectations, retain full check
results and verify unchanged sibling file hashes. It requires one closed,
connected, outward solid and always checks topology and triangle contacts.
Optional material checks accept up to 1024 named probes with explicit expected
intervals through `mesh.check_material_intervals_batched`; the original checker
keeps its 32-probe limit. Neither API invokes a native or Blender process.

```sh
python3 scripts/check_handoff.py --directory DELIVERY --spec checks.json --report handoff-report.json
```

The runner retains the full report, then seals and verifies the explicit files,
specification and report only when every requested check passes. See the
[specification and failure contract](handoff.md) before authoring expectations.

## Move a retained indexed cage region

To move several coordinates in one revision, give `move-indexed-regions` an
array of moves. Each selector sees the original cage. For example, this
`moves.json` changes two X coordinates and one Z coordinate at a sloped end:

```json
[
  {"where":{"x":2,"y":0},"count":2,"axis":"x","to":2.5},
  {"group":"upper","where":{"x":2,"y":0},"count":1,"axis":"z","to":1.25}
]
```

```sh
PYTHONPATH=sdk/python python3 -m mesh move-indexed-regions --source SOURCE --step body --moves moves.json --tolerance 1e-6 --binary target/release/mesh-cli --reference --out FRESH_OUT
```

Choose each `to` or `delta` from your physical drawing. A vertex can move
on multiple axes. A second write to the same coordinate rejects the batch.
The receipt records the selected source indices, both full-cage checks run,
and the delivered OBJ comes from a fresh native reopen. From Python use
`mesh.move_indexed_regions(source, step="body", moves=moves, tolerance=1e-6,
binary=binary, reference=True, out=out)`.

For a retained program containing one `indexed_surface` step, move a
named vertex group with one command (replace the paths and authored names):

```sh
PYTHONPATH=sdk/python python3 -m mesh move-indexed-region --source SOURCE --step body --group rim --count 4 --axis z --delta .05 --tolerance 1e-6 --binary target/release/mesh-cli --reference --out FRESH_OUT
```

Or select original coordinates with exact conditions, combined with a group
when supplied:

```sh
PYTHONPATH=sdk/python python3 -m mesh move-indexed-region --source SOURCE --step body --where x=0 --where z=.5 --count 2 --axis x --to -.1 --tolerance 1e-6 --binary target/release/mesh-cli --reference --out FRESH_OUT
```

The selection is frozen before editing and must match `--count`. Choose exactly
one of `--delta` and `--to`. The Python equivalent is
`mesh.move_indexed_region(source, step="body", group="rim", count=4, axis="z",
delta=.05, tolerance=1e-6, binary="target/release/mesh-cli", reference=True,
out=fresh_out)`; conditional selection uses `where={"x": 0, "z": .5}`.
Both preserve the source, verify a fresh native reopen and deliver a receipt.
`--reference` selects CPU execution; omit it for GPU execution.

For an affine edit across XYZ, use `transform-indexed-region`. Its three matrix
rows compute destination X, Y and Z from each frozen original `[x,y,z,1]`.
For example, a quarter turn around the Z axis through pivot `(1,0,0)`, followed
by translation `(0,0,.25)`, uses:

```sh
PYTHONPATH=sdk/python python3 -m mesh transform-indexed-region --source SOURCE --step body --group rim --count 4 --matrix '[[0,-1,0,1],[1,0,0,-1],[0,0,1,0.25]]' --tolerance 1e-6 --binary target/release/mesh-cli --reference --out FRESH_OUT
```

Use `--matrix-file matrix.json` instead to read those rows from a file (`-` reads
stdin). Choose a region and matrix compatible with the cage's face planarity,
connectivity and saved quality policy. The transform preserves bound coordinate
parameter identities and slopes by changing local offsets; it does not rotate the
parameter controls. All three destinations use the original coordinates, with no
intermediate in-place updates. Group and `--where` selectors are count checked
against that same original cage. Full original and revised cage checks, saved
target updates, atomic publication and fresh native reopen follow the move API.
`--require-convex` additionally certifies both cages.

The Python equivalent is `mesh.transform_indexed_region(source, step="body",
group="rim", count=4, matrix=[[0,-1,0,1],[1,0,0,-1],[0,0,1,.25]],
tolerance=1e-6, binary=binary, reference=True, out=fresh_out)`.

`mesh.cage_policy(vertices, faces, tolerance=tol, max_triangles=limit)` supplies
`checks` and `export_checks` for `build(..., **policy)`. It checks one closed,
outward shell, consistent connectivity and exported coverage of each indexed
panel. It does not establish a general absence of intersections between panels.
Native geometry validation remains authoritative. See [indexed cage edits and
limits](indexed.md#move-a-retained-region).

## Draw and edit a polygon prism

This runnable example builds a concave polygon prism without named parameters,
then edits one retained outline coordinate. Coordinates are in metres. Outline
indices start at zero in the authored order. The example creates a fresh output directory.

```sh
export PYTHONPATH=sdk/python
mkdir -p artifacts/local
out=$(mktemp -d artifacts/local/prism-XXXXXX)
cat > "$out/drawing.json" <<'JSON'
{
  "kind": "simple_prism", "dimensions": {},
  "outline": [[0,0], [2,0], [2,1], [1,0.5], [0,1]],
  "height": 0.5, "plane": "xy", "origin": [0,0,0],
  "tolerance": 0.00001, "volume_tolerance": 0.0001, "max_triangles": 32
}
JSON
python3 -m mesh draw --reference --binary target/release/mesh-cli --spec "$out/drawing.json" --out "$out/initial"
python3 -m mesh inspect --reference --source "$out/initial/native.mesh.json" --dimension-target
python3 -m mesh edit-prism-corner --reference --source "$out/initial/native.mesh.json" --index 3 --expect 1 0.5 --to 1 0.75 --out "$out/edited"
```

In a standalone delivery folder with `sdk/` and `./mesh-cli`, the same edit
reads the supplied native file directly.

```sh
PYTHONPATH=sdk python3 -m mesh edit-prism-corner --reference --binary ./mesh-cli --source native.mesh.json --index 3 --expect 1 0.5 --to 1 0.75
```

`draw` defaults to `--out .` and publishes `native.mesh.json`, `model.obj`, and
`original-receipt.json`. The corner edit publishes `revised-native.mesh.json`,
`revised.obj`, and `revised-receipt.json`; it guards the old coordinate and
preserves the source. Both verify a fresh native reopen and the delivered OBJ
against the retained physical drawing target, and record checks and file hashes
in the receipt. Discovery uses `inspect --dimension-target` to read the saved
outline and `python3 -m mesh --help` to list routes. `--reference` explicitly
selects CPU execution; omit it for GPU execution.

A flat drawing accepts only zero declared dimensions (omitting `dimensions` also
works). For named dimensions, use the explicit `{"drawing": {...},
"parameter_bounds": {"width": {"min": 0.1, "max": 0.4}}}` envelope to declare the bounds. `edit-prism-corner` supports retained literal polygon-prism
coordinates; use named parameter revision or [guarded source editing](source-edit.md)
for other drawings. `draw` also supports rectangular profiles with holes, box
unions, and regular polygon sections. See [drawing definitions and limits](drawings.md).
For separately authored physical expectations, construct the model and
[dimension target](dimension-policy.md) independently.

## Build, verify, revise

This complete example creates a fresh directory and keeps the original source:

```python
from pathlib import Path
from tempfile import mkdtemp
from mesh import Parameter, Rectangle, build, extrude, revise

Path("artifacts/local").mkdir(parents=True, exist_ok=True)
out = mkdtemp(prefix="model-", dir="artifacts/local")
width = Parameter("width", .20, .12, .40)  # value, minimum, maximum
part = extrude(Rectangle((width, .10)), .01)
checks = {"components": 1, "euler_characteristic": 2,
          "boundary_loop_count": 0,
          "volume": {"min": .00019, "max": .00025}}
options = dict(binary="target/release/mesh-cli", reference=True, out=out,
               verify=True, receipt=True, checks=checks,
               export_checks={"panels": {"tolerance": 1e-6}})  # optional
first = build(part, **options)
edited = revise(first["paths"]["native"], {"width": .24}, **options)
print(out, edited["paths"]["receipt"])
```

`reference=True` selects CPU reference execution; omit it for GPU execution.
Author metres by default; `metres_per_model_unit=.001` converts millimetres to
metres at export and measurement. Native coordinates retain model units.

Build writes `native.mesh.json`, `model.obj`, `original-receipt.json`;
revision writes `revised-native.mesh.json`, `revised.obj`, `revised-receipt.json`.
Existing filenames are protected. Receipts contain the returned report:
`paths`, `parameters`, `mesh`, `checks`, `verification`, optional `export_checks`,
and `delivery_receipt.sha256` (`native`, `obj`). No manual hashing is needed.
Verified revisions also include `edit_receipt.source_sha256`, parameter changes
and `unchanged_retained_program_fields`.

`verify=True` reopens native history in a fresh process, checks identity,
revision and retained program, compares OBJ bytes, and independently checks
exported topology. [Physical checks](measure.md) support bounds, volume, rays and
nearest distances. Optional [panel/landmark checks](panel-check.md) validate
exported planar coverage or authored corners before publication. For a straight
polygon extrusion, `simple_prism_checks(outline, height, plane="xz",
origin=(0, y, 0), tolerance=tol)` creates the panel check from physical dimensions.
For a rectangular plate with rectangular through-openings, use the
[extruded profile check](box-check.md) to verify caps, walls and open space.

For independent physical checks on a straight extrusion, pass
`**simple_prism_policy(...)` or `**rectangular_profile_policy(...)` to
`build`, `revise` or `patch_source`. Supply the expected dimensions, distance
and volume tolerances, and triangle budget once. The policy checks the native
bounds, topology and volume and examines the delivered triangles. The same
target works in the CLI with `--dimension-policy FILE`. Use `--target NAME=VALUE`
to revise a declared target dimension independently of the native parameter edit.
Pass `dimension_policy=descriptor` to retain a target in a native delivery;
later edits use `use_saved_target=True, target_values={...}`. CLI retention is
explicit with `--retain-target`; discover names with `inspect --dimension-target`
and reuse them with `--use-saved-target --target NAME=VALUE`.
[Dimension policies](dimension-policy.md)

### Keep a drawing target with the native file

Pass `dimension_policy=target` to `build` to save an independent drawing with
the native. The policy checks physical bounds, volume, topology and exported
surfaces. A later editing process can inspect it with `mesh inspect --source
SOURCE --dimension-target` (via `python3 -m mesh`). Declare only the dimensions you expect to vary. For example, the
target below describes a tapered three-sided section in world metres:

```python
target = {"kind": "faceted_sections", "sides": 3,
          "dimensions": {"end_height": 0.5},
          "sections": [{"station": 0, "radius": 0.2},
                       {"station": {"parameter": "end_height"}, "radius": 0.1}],
          "tolerance": 1e-6, "volume_tolerance": 1e-7, "max_triangles": 64}
# At build: build(part, dimension_policy=target, verify=True, receipt=True, ...)
# After reopening, change the native parameter and the expected drawing dimension.
# revise(source, {"height": 0.6}, expected_parameters={"height": 0.5},
#        use_saved_target=True, target_values={"end_height": 0.6},
#        verify=True, receipt=True, ...)
```

The drawing travels inside a full-history ordinary checkpoint. A stale target or
failed geometric check rejects delivery. See the [drawing table](drawings.md)
for all supported kinds. Use
`grid_panels=True` on a box union when exact exposed grid panels are required.
[Dimension targets](dimension-policy.md) · [Box and section targets](solid-policy.md)

## Choose a constructor

| Input | Entry point and convention |
| --- | --- |
| Profile and holes | `extrude(outer, height, holes=None, plane=Plane.xy())`; XY normal +Z, XZ -Y, YZ +X |
| Radial outline | `revolve([(radius,z), ...], segments=32)`; about +Z, +X toward +Y |
| Parallel profiles | `parallel_loft([(station, shape), ...], plane="xy", origin=(u,v))`; absolute stations along plane normal; accepts `Sketch` holes |
| Arbitrary section planes | `loft([(Sketch(outer, holes), Plane(...)), ...])` |
| Fused axis-aligned boxes | `Program().add("body", box_solid(boxes))`; each box has `min` and `max` XYZ corners, including moving parameter planes. Use `export_checks={"box_union": {"boxes": target_boxes, "tolerance": tol}}` to check the delivered surface against physical boxes in metres. [Box solids](boxes.md) |
| Orthogonal occupied cells | `Program().add("body", cell_solid(x, y, z, cells))`; world plane arrays, zero-based `(i,j,k)` cells |
| Separate named boxes in one GLB | [Layout](layouts.md): `box(name, lo=..., hi=...)`, `split_span(lo, hi, count, gap=0, margin=0)`, then `build_assembly(layout, translation_tolerance=tol, ...)`. Reopen with `revise_assembly(source, values, ...)`. Both accept `native_name`, `glb_name` and `export_checks={"tolerance": tol, "closed_outward": True, "max_triangles": limit}` to verify drawn pieces. Use `assembly_box_policy` for fixed bounds and equal-width rows with specified gaps and end reveals. |
| XYZ polygon loops | `Program().add("body", indexed_surface(points, faces))`; zero-based indices |
| Matched XYZ rings | `Program().add("body", ring_solid(rows, side_triangles=False))` |
| Formula surface | `surface_program("u", "v", "rise*u*v", u_segments=16, v_segments=12, parameters=[rise])` |

Shapes include `Rectangle(size, center=(0,0))`, `Circle(radius)`,
`RegularPolygon(radius, sides=6, rotation_degrees=0)` (first vertex +u),
`RoundedRectangle(size, radius)`, `Slot(length, width)` and `Polygon(points)`.
Use `Parameter` for editable dimensions and `.ref(scale=.5, offset=.01)` for
native affine coordinates. Every edit revalidates native geometry.

## Discover and edit a saved source

Replace `SOURCE` with the frozen original native path and `FRESH_OUT` with a
new output directory. Inspection discovers retained dimensions; revision preserves
the original:

```sh
PYTHONPATH=sdk/python python3 -m mesh inspect --reference --source SOURCE
PYTHONPATH=sdk/python python3 -m mesh revise --reference --source SOURCE --expect width=.20 --set width=.24 --out FRESH_OUT --verify-reopen --receipt
```

For a saved **assembly**, use `inspect-assembly` to list named instances and
retained controls. A revision can check the old values, edit, reopen, verify
the GLB, and save its receipt in one command:

```sh
PYTHONPATH=sdk/python python3 -m mesh revise-assembly --reference --source SOURCE --expect width=4 --set width=6 --out FRESH_OUT --export-checks checks.json
```

Supply your [GLB measurement policy](layouts.md) in `checks.json`. In a standalone
SDK folder use `PYTHONPATH=sdk` and pass `--binary ./mesh-cli`.

For a dimension stored in a named program step, inspect the step and
[patch the retained source](source-edit.md). Adding `--verify-reopen --receipt`
delivers the OBJ from the second process and records the guarded fields, native
program digests and file hashes. Python callers can pass the patches and check
dictionaries directly to `mesh.patch_source(..., verify=True, receipt=True)`.

## Detailed references

[Solids](solids.md), [sections](sections.md), [cells](cells.md),
[outlines](outlines.md), [profiles](profiles.md), [indexed geometry](indexed.md),
[fields](fields.md), [field checks](field-check.md), [callback surfaces](surfaces.md),
[programs/Booleans](programs.md), [layouts/assemblies](layouts.md),
[guarded source edits](source-edit.md), [vertex edits](polygons.md),
[Static GLB inspection](glb-check.md), [OBJ checks](obj-check.md), [delivery](delivery.md),
[CLI options](solid-cli.md), [JSONL/recovery](transport.md).

Use the [explicit attribute preservation guard](attribute-preservation.md) to audit
protected features on a current document, immutable candidate or retained prepared
token before committing that exact checked token and revision.

`repair_triangle_quality(client, options, expected_revision=...)` is a thin,
read-only transport for Rust's count-preserving planar triangle repair. Pass native
`options` with explicit `limits` (`LodQualityLimits`); `max_flips` defaults to 32
and `max_attempts` to 256 in Rust. It returns the complete authoritative envelope,
including `success`, `changed`, both quality reports, protected attributes, counts,
termination and rejection diagnostics. Python preserves u64 revisions, validates
the envelope and propagates native rejection/timeouts without retry or publication.
Geometry and acceptance remain in Rust. This is separate from the collapse-based
`repair_mesh_quality` and the repair/LOD pipeline.

For opt-in count-preserving flips before quality LOD repair/reduction, forward
`"triangle_repair": {}` inside `derive_quality_lod` options, or inside
`export_quality_lod`'s `pipeline`. Optional `max_flips` defaults to 32 (0..=256)
and `max_attempts` to 256 (0..=4096). Rust inherits the exact pipeline limits,
forwards best-effort flip output into collapse repair, retains the complete
optional stage report, and checks final quality/attributes against the original
source. Omission preserves existing behavior; Python does not decide acceptance.
See the [focused frozen-panel driver](../../scripts/review_flip_quality_pipeline.py).

Quality LOD export accepts explicit `texture_files` mapping authored URI strings to
local static PNG paths; Python performs transport only. See the
[embedded PNG contract](../../docs/quality-lod-export.md#explicit-embedded-png-textures)
for exact limits and fidelity scope. Focused transport check:
`python3 scripts/test_mesh_quality_export.py`.

To raise a curved bezel around an existing vent, use the ordinary
[extrude_perforated_region program](../../docs/extrude-perforated-region.md)
through the generic `client.apply`/`client.prepare` API. Program holes use exact
min/max Edge Targets; named-selection holes require `name`, `selection` and
`expected_count`. These secondary counts are checked before publication.

For two retained housing halves with a finite physical gap, use the ordinary
[parting_cut program](../../docs/parting-cut.md) through the generic `client.apply`
and `client.prepare` methods. Program changes re-evaluate both planes and source
fields; count-check source names that expand onto both halves.

For a logical panel with named openings, use the ordinary
[shell_holed_sheet program example](../../docs/shell-holed-sheet.md) through
`client.apply` and `client.prepare`. It retains front/back hole storage and
names while existing `shell_finish` keeps its original input domain.

Read an authored f64 cross-section of a live ordinary program with
`client.inspect_section(target, plane, expected_revision=revision)`, or query a
private edit with `pending.inspect_section(target, plane)`. Queries preserve the
program, receipts and preview token. See the [ordinary section guide](../../docs/inspect-section.md)
for count-checked targets and a reusable gasket.
