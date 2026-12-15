# Named box assemblies

## Center and attach parts

`flush_box` attaches a new box to one of the six signed axis faces of an
earlier box. Its other two axes stay centered. The shared expressions are
saved in the native assembly and participate in subsequent parameter edits.
The optional `gap` must stay nonnegative across its declared bounds.

```python
from mesh import Layout

layout = Layout()
width = layout.parameter("width", 4, min=2, max=8)
layout.box("case", lo=(0, 0, 0), hi=(width, 2, 1))
layout.flush_box("lid", against="case", face="+z", size=(width, 2, .125))
layout.flush_box("handle", against="lid", face="+z", size=(1, .25, .25))
```

Use `layout.centered_span(0, width, 1)` for a pair of endpoints centered
between arbitrary authored planes. These relationships bind dimensions and
placements. The parts stay separate, and may overhang the supporting face.
Supply a placement tolerance when building, then check the delivered bounds
or gaps against the physical tolerances for your asset.

## Build, verify and revise

Use the standard-library `mesh_assembly_author` helpers to publish a native asset,
GLB and JSON evidence together. They reuse `mesh_delivery` to reopen the staged
native file in a fresh process with the same binary/backend, compare the complete
resolved assembly and retained asset inspection, and compare exact GLB bytes.
The delivered GLB is the actual second-process export.

```python
from pathlib import Path
from tempfile import mkdtemp
from mesh import Layout, build_assembly, revise_assembly

Path("artifacts/local").mkdir(parents=True, exist_ok=True)
out = Path(mkdtemp(prefix="assembly-", dir="artifacts/local"))
layout = Layout()
width = layout.parameter("width", 4, min=2, max=8)
layout.box("block", lo=(0, 0, 0), hi=(width, 1, 2))
layout.box("cap", lo=(0, 0, 2.05), hi=(width, 1, 2.25))
checks = {"closed_outward": True, "max_triangles": 24, "tolerance": 1e-6,
          "distances": [{"axis": "z", "from": ["block", "max"],
                         "to": ["cap", "min"], "metres": .05}]}
opts = dict(binary="target/release/mesh-cli", reference=True, export_checks=checks)
original = build_assembly(layout, out=out/"build", translation_tolerance=1e-6,
                          native_name="parts.mesh", glb_name="parts.glb", **opts)
revised = revise_assembly(original["paths"]["native"], {"width": 6}, expected_parameters={"width": 4},
                          out=out/"edit", **opts)
print(revised["paths"]["evidence"])
```

`build_assembly(layout, values=None, *, binary, out=".", translation_tolerance,
reference=False, native_name="model.mesh", glb_name="model.glb",
evidence_name="evidence.json", export_checks=None)` requires an explicit finite nonnegative placement
tolerance. Optional `values` updates shared controls in one native transaction.
The input `Layout` and its original control values are unchanged.
`revise_assembly(source, values, *, binary, out=".", reference=False, ...)` accepts
a saved native asset and the same filename options. It retains authored parameter
bounds, expressions and translation tolerances. Pass `{}` for unchanged delivery.
The native source is never written. Unknown or out-of-bounds controls reject.
Neither helper retries, bakes geometry, combines independent parts or changes
executor after rejection. GLB uses native metres and the native Z-up to glTF
Y-up export transform.

For a saved assembly, `python3 -m mesh inspect-assembly --reference --source SOURCE`
returns its controls and drawn instance names. Supply `expected_parameters` to
`revise_assembly`, or repeated `--expect NAME=VALUE` flags to `revise-assembly`,
to check selected old values before applying changes. You can also guard
controls that should stay unchanged. The edit receipt records matched values in
`edit.expected_parameters`. Use `--native-name`, `--glb-name` and
`--evidence-name` to choose the three output filenames.

Names must be three distinct simple filenames, without directory components.
`out` may already contain unrelated files. Files are staged privately and then
created at the exact selected paths without replacement. A late collision rolls
back this attempt's published files; failures remove private staged outputs.
The evidence JSON is published last as the completion marker. Readers can briefly
observe earlier files during publication, so check the evidence and its hashes.
The report's `paths` names actual final files; the JSON file equals that report.
`native_sha256` and `export_sha256` hash final bytes. Independent named-instance
bounds and triangle counts remain under `measurements`; identity, control values/bounds, named part identities and topology counts remain
under `asset_inspection`. Canonical SHA-256 digests cover each part program, the
complete parametric definition and the complete retained inspection report; large
programs and binding trees are retained in the native file rather than copied
into evidence. Edits compare requested values directly (including signed zero)
and compare exact canonical retained bindings and parameter bounds. Revisions
add `edit` with input/output revisions, named control changes and source hash.
These are bounded native/export checks, not visual quality or clearance claims.


## Read and edit an existing ordinary part

`Assembly.open(client, path)` retains the native history and returns the same
caller-owned handle. Its internal ordinary status and asset-load requests use
compact responses. `Assembly.inspect()` still returns the full inspection by
default; pass `detail="compact"` when stored identities/counts are sufficient.
The handle never closes or replaces your `Client`.

For a saved ordinary guide part with an original `length` control whose bounds
include 2.5, read the actual published names and guards before making an edit:

```python
from mesh_kernel import Client
from mesh_layout import Assembly

with Client("target/release/mesh-cli", reference=True) as client:
    assembly = Assembly.open(client, "guide.native.json")
    status = assembly.inspect(detail="compact")
    source = assembly.inspect_part_program(
        "guide", expected_asset_id=status["asset_id"],
        expected_revision=status["revision"])
    path_name = next(step["name"] for step in source["source"]["program"]["steps"]
                     if step["resource_kind"] == "path")
    path = assembly.inspect_part_path(
        "guide", path_name, expected_asset_id=status["asset_id"],
        expected_revision=status["revision"], distances=[0.0])
    print(path["document_id"], path["part_revision"], path["report"]["samples"])
    edited = assembly.set_part_parameters(
        "guide", {"length": 2.5}, expected_revision=status["revision"],
        request_id="guide-length-edit")
    assembly.save_compact("guide-edited.native.json")
```

Part-program inspection defaults to compact ordered names/resource kinds and
parameter values/bounds; `detail="full"` returns the complete authored program.
Part-path inspection returns the ordinary f64 `report` in **part-local**
coordinates, without instance/resource transforms. Omitted distances means an
empty sample list. Optional `parameterization="ideal_clothoid_arclength"` or
`parameterization="ideal_arc_arclength"` has the
same direct-clothoid and distance checks as ordinary path inspection. Both reads
require the explicit asset identity/revision and ignore pending candidates.

`set_part_parameters` sends one `asset_apply → edit_part → set_parameters` request,
with the caller's explicit revision, and never retries. It edits original ordinary
part controls; use existing `Assembly.set_parameters` for controls owned by an
existing shared asset parametric definition, including layout bindings. The thin
part method does not create a new shared definition or change binding ownership.
All original numeric, modeling and transaction guards still apply. After a timeout,
recover through the caller-owned Client before deciding what to do next.

`save_compact(path)` keeps the same full history/checksum/undo/replay as `save(path)`
and changes only native JSON indentation; it is separate from compact inspection
responses. The normal `save` request remains unchanged.

## Check exported dimensions

An optional `bounds` mapping names **every drawn instance exactly**, using native Z-up metre min/max
vectors. Names must be unique in both the GLB and retained native assembly;
missing, extra, misspelled or ambiguous names reject. Coordinates are decoded
from POSITION/index accessors and composed drawn-node world transforms, then
converted from glTF Y-up to native Z-up. Accessor bounds metadata alone is not
used as the measured geometry. `tolerance` is an explicit finite nonnegative
absolute coordinate tolerance in metres. No tolerance is inferred from the
placement tolerance. Supply `{"tolerance": your_tolerance}` without `bounds` to
compare every decoded instance extent to its retained native measured extent.
For explicit targets, supply values such as
`{"block": {"min": [0, 0, 0], "max": [4, 1, 2]}, "cap": {"min": [0, 0, 2.05], "max": [4, 1, 2.25]}}`
for the example build. Update dimension targets for the revised model.

Use up to 256 `distances` assertions to check widths, offsets and gaps in the exported file.
Each assertion subtracts the named `from` world bounding plane from the `to`
plane on one axis. Use two planes of one piece for its width, or planes of
different pieces for a gap. The result is signed and measures only that axis.
Surface-to-surface clearance in 3D requires a separate geometric check. Both
explicit bounds and distances require an absolute `tolerance` in metres.
Receipts include each requested measurement and its error.

For an ordered group, `mesh_assembly_author.repeated_dimensions` expands one
independent width and spacing target into a check for **every** member and every
adjacent gap. Optional boundary planes and a pair of reveal targets check both
ends. Combine groups by concatenating their returned lists:

```python
from mesh_assembly_author import repeated_dimensions
checks = {"tolerance": .002, "distances": repeated_dimensions(
    ["slat_0", "slat_1", "slat_2", "slat_3"], axis="x",
    width=.46, spacing=.04, start=["frame", "min"], end=["frame", "max"],
    reveals=(.02, .02))}
```

Supply targets independently from the brief or design contract; the helper never
infers them from exported bounds or a layout expression. Names must explicitly
list 1–126 distinct instances in spatial order. `direction=1` means increasing
axis coordinates; `direction=-1` means decreasing coordinates and produces
signed negative plane distances. Width must be positive, spacing and reveals
nonnegative, with finite lossless f64 inputs. Boundary instances must be separate
from group members. Supply `start`, `end` and `reveals` together or omit all three.
Each generated assertion is retained in the ordinary per-measurement receipt;
unknown names, reversed order or incorrect targets reject during export checking.
No member is sampled or skipped. Combined lists retain the 256 assertion limit.
These are bounding-plane dimensions, with the same clearance limitations above.

To author every absolute box target together, use `assembly_box_policy` with
fixed design bounds and repeated rows. This runnable generic example describes
three panels across a separate frame:

```python
from mesh_assembly_author import assembly_box_policy
checks = assembly_box_policy(
    {"frame": {"min": [0, 0, 0], "max": [4, 1, 2]}},
    rows=[{"names": ["panel_a", "panel_b", "panel_c"], "axis": "x",
           "start": ["frame", "min"], "end": ["frame", "max"],
           "reveals": [.1, .1], "gap": .1,
           "transverse": {"y": [-.04, 0], "z": [.1, 1.9]}}],
    tolerance=.002, max_triangles=48)
```

The helper computes equal widths from independent fixed target planes, generates
all member min/max bounds and all width/gap/reveal assertions, and requires
`closed_outward=True`. Pass additional ordinary assertions as `distances=[...]`.
The result is the existing `export_checks` dictionary. Update fixed targets for
each revised design; no live geometry is consulted. Row names cannot collide
with fixed names or earlier rows. Boundary names must belong to fixed boxes.
`transverse` supplies increasing bounds on exactly the other two axes; optional
`direction=-1` orders the row from higher to lower coordinates. Each row permits
1–126 members, with at most 256 total boxes and 256 total distance assertions.
Finite f64 conversion must retain positive widths, gaps and reveals. Exact rational
comparisons check generated separations against the specified tolerance without
widening it; even a generous tolerance cannot hide a collapsed positive increment.
A zero tolerance may reject a span whose equal subdivisions cannot be represented
exactly. All target inputs remain subject to finite lossless f64 validation.

`closed_outward=True` requires each drawn piece to have no boundary,
nonmanifold edge/vertex, inconsistent winding, degenerate or duplicate triangle,
and positive signed volume in **every connected component**. Only exactly equal
transformed positions are identified across corner seams: no epsilon welding or
geometry repair occurs. This does not certify lack of self-intersection or
intersections between pieces. `max_triangles` bounds the total drawn triangle
count, including instance multiplicity. Unknown check fields and invalid types
reject; unsupported GLB content follows the bounded
[GLB inspection contract](glb-check.md).

Checks run against the staged, verified second-process GLB before any final file
is published. Failed expectations leave sources and unrelated files unchanged
and remove this attempt's private outputs. The receipt's `export_checks` records
compact per-piece decoded bounds, topology counts, any requested bounds errors
and closed/outward result, plus total counts, the explicit policy and its digest,
and the exact export hash. It describes the delivered revision; it does not
predict that future edits will satisfy the same bounds.

## Repeat parts across a changing span

`layout.split_span(lo, hi, count, gap=0, margin=0)` divides one interval into
equal-width parts. Endpoints, the gap between parts, and the margin at each end
accept constants or expressions belonging to this layout, in model units.
The result is a list of endpoint pairs that can drive box dimensions or placement.

```python
layout = Layout()
length = layout.parameter("length", 2, min=1, max=3)
spacing = layout.parameter("spacing", .04, min=0, max=.1)
reveal = layout.parameter("reveal", .04, min=0, max=.1)
for i, (a, b) in enumerate(layout.split_span(0, length, 4, gap=spacing, margin=reveal / 2)):
    layout.box(f"slat_{i}", lo=(a, 0, 0), hi=(b, .3, .02))
```

Choose 1–126 divisions and enough space for a positive part width. Each source
part retains the authored interval expressions and shared control bounds, so a
fresh-process revision can change `length`, `spacing` and `reveal` together.

Gap and margin must be provably finite and nonnegative over **all retained
parameter min/max ranges**. The SDK uses conservative interval arithmetic for
`+`, `-`, `*`, `/` and negation, rejecting possible negative results, overflow or
a denominator range containing zero. A currently positive expression whose
allowed controls could make it negative rejects immediately. Correlated
expressions such as `spacing - spacing` may also reject because the proof treats
references independently; use a literal zero or a simpler bounded expression.
Bounds are never tightened and expressions are never clamped or rewritten.
The native expression API has no general inequality-guard binding, so this range
proof prevents later accepted parameter edits from introducing negative spacing.

Width is checked at construction. When the returned intervals drive `box()`,
native positive-size and precision guards also reject a later edit that exhausts
the span after margins and gaps. This does not preapprove every control
combination or add a clearance guarantee beyond the existing represented
coordinates and explicit placement conversion tolerance.


## Direct native session

Use the lower-level client for transactions, recovery, and export options.

```python
from pathlib import Path
from mesh_kernel import Client
from mesh_layout import Layout, Assembly

out = Path("artifacts/local/layout-example")  # choose a fresh directory
out.mkdir(parents=True, exist_ok=False)
layout = Layout()
width = layout.parameter("width", 4, min=2, max=8)
layout.box("block", lo=(0, 0, 0), hi=(width, 1, 2))
with Client("target/release/mesh-cli", reference=True) as client:
    asset = layout.build(client, translation_tolerance=1e-6)
    asset.set_parameters({"width": 5})
    asset.save(out / "block.mesh")
    asset.export_glb(out / "block.glb")
with Client("target/release/mesh-cli", reference=True) as client:
    asset = Assembly.open(client, out / "block.mesh")
    asset.set_parameters({"width": 6})
```

`Layout.box(name, *, lo, hi)` requires three increasing finite components.
Parameter expressions support `+`, `-`, `*`, `/`, unary negation and reflected
arithmetic with finite constants; expressions belong to their originating layout.
Duplicate box/control names reject. Build requires a fresh ordinary session and
publishes all parts, instances and bindings in one asset transaction after entering
asset mode. A failed build batch leaves an empty asset at revision zero.
Parametric placement requires explicit finite nonnegative `translation_tolerance`,
the per-component f64-to-f32 conversion bound; native geometry guards still apply.
Bounds do not certify every future parameter combination: invalid updates reject
atomically. `asset.inspect()` returns the current native asset report. `save()`
preserves native history; `export_glb(path, *, options=None)` uses native material
options. Output directories must already exist. Use `client.call()` for asset
undo/redo and other advanced commands. After a timeout, recover the outstanding
response and inspect before continuing; build and updates never retry mutations.
