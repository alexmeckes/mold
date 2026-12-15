# Edit a local native program field

For saved indexed parts, [print control values and affected vertices](edit-files.md#find-the-controls-first)
with `mesh.describe_edits`. Use `mesh.edit_files` to apply the revisions by file key.

For an indexed step, start with `mesh.help_surface()` and check
`doc.surface().controls()`. Use `doc.set_parameters(...)` for an existing
dimension. For a repeated local edit, [save the group on the first move](surface-edit.md#shortcuts-for-repeated-edits).
For instance, `doc.surface().vertices(where={"z": 1}, count=4, remember="lid").shift(z=.25).apply()`
keeps those four vertices addressable as `"lid"` even when other points later share their height.

Use `mesh_source_edit` when an ordinary native construction program has no suitable
parameter for a local change. It replaces guarded fields of explicitly named,
uniquely matched top-level steps, then submits the complete definition through the
kernel's atomic `replace_program` command. Geometry, base handling, attributes,
outputs and downstream regeneration remain native. Precise feature stacks use the
separate precise API; baked documents without an active program are rejected.

Inspect the existing source first:

```sh
python3 sdk/python/mesh_source_edit.py inspect --source original.mesh.json
python3 sdk/python/mesh_source_edit.py inspect --source original.mesh.json --step body
```

The first command prints document identity/revision, retained parameter definitions and a compact step name/kind list; the second prints one complete
step definition. These CLI commands load the native source through the configured
executor. GPU execution is the default; add `--reference` explicitly for CPU
reference execution. `--binary` selects an existing executable; nothing builds Rust.

The public CLI also accepts `python3 -m mesh inspect --source original.mesh.json
--step body`. It retains the usual inspection summary and adds `step`, the complete
exactly named top-level definition. Unknown names reject; there is no prefix or
case matching. `--dimension-target` can be combined with `--step` and retains its
usual saved-target output. Without `--step`, the public inspection output is unchanged.

Indexed region batch reports provide concise whole-cage coordinate tallies:
`total_coordinate_count` is three times the original cage vertex count,
`changed_coordinate_count` counts distinct accepted `(vertex index, axis)` writes,
and `unchanged_coordinate_count` is their difference. Thus changed plus unchanged
equals total, including coordinates outside all selected regions. Overlapping
regions on distinct axes each contribute one write; duplicate writes and represented
no-ops reject. These batch-only tallies appear in the report and saved receipt;
single-region reports retain their existing shape. The tallies do not repeat the
coordinate arrays.

For a compatible program whose `body` step is a box, a patch file could contain:

```json
[
  {"step":"body", "path":["action","size",0], "expected":2.0, "value":3.25},
  {"step":"body", "path":["action","size",2], "expected":6.0, "value":8.0}
]
```

Author expectations from the inspected definition. Paths are arrays of exact JSON
object keys and zero-based integer array indices. Every path must address an
existing field below the step's `action`; insertion, deletion, renaming the step,
duplicate paths and parent/child overlaps are rejected. All expectations compare
against one original definition before any changes. JSON types and values must
match exactly: `2` differs from `2.0`, and `true` differs from `1`. Expectations are never converted, rounded or repaired; Python integers preserve
u64 values. Verified replacements anticipate only exact native f64 serialization
as described below.
Floating-point signed zero is also checked: `-0.0` differs from `0.0`.
Nonfinite values, nonzero floating literals that underflow f64, and duplicate
object keys in CLI patch JSON are rejected. At most
128 patches and 32 path elements are accepted. JSON values are limited to 64 nesting
levels; the CLI bounds patch-file/stdin reads to 1 MiB and requires input bytes
plus a newline to fit that bound, rejecting over-limit input before parsing. The resulting native request still has the
client's existing 1 MiB transport bound; none of these checks relaxes kernel limits.

```sh
python3 sdk/python/mesh_source_edit.py patch --source original.mesh.json \
  --patch changes.json --out delivery --verify-reopen
```

`--patch -` reads the JSON array from stdin. The original native file is read only.
The output directory may already exist: `revised-native.mesh.json` and `revised.obj`
are published together without replacing existing files. A collision rolls back
any newly published counterpart. Unrelated files remain untouched. Native saving
uses `save_full_history`; OBJ export uses metres at one metre per model unit.
`--verify-reopen` reloads the staged native in a fresh client and checks document
identity/revision, backend/adapter and identical exported OBJ bytes before publishing.
It also compares the entire retained program with the intended patched definition
captured from the transaction's guarded snapshot, preserving all unpatched fields.
The delivered OBJ is the export produced by that second fresh process. The report
records its SHA-256 and the intended retained-program SHA-256. Verified edits accept
an integer replacement in a field already retained as f64 only when the integer is
exactly representable as f64; this anticipates native Scalar serialization without
rounding lossy inputs. Existing integer fields, untouched fields and signed float
zero remain exact. This also applies recursively within replaced lists/objects
where corresponding original fields exist; other authored JSON types stay unchanged.
The optional verification does not prove design quality or continuous clearance.
The CLI prints compact changed-step/field counts, document identity/revision,
full-history encoding and output paths, plus optional reopen verification. It does
not print the potentially large regenerated-entity receipt. Verified edits include
an `edit_receipt` with source hash, guarded document/revisions, before/after program
digests and concrete expanded patch guards. `--receipt` additionally publishes
`revised-receipt.json` containing that evidence, native/OBJ SHA-256 hashes and the
expected delivery filenames. It enables intended-program checking even without
`--verify-reopen`; only `--verify-reopen` proves a separate process reopened it.
The receipt is linked last. Any filename collision rolls back this attempt's
published files, including when an existing receipt causes the collision. The Python edit API
continues to return that complete native apply result. Counts exclude authored
replacements that are exactly equal to their expected original value. Verified
counts also exclude exact integer-to-f64 serialization no-ops such as `3.0` to
`3`; the native replacement still creates its usual revision.

For a complete Python delivery, use `mesh.patch_source` with in-memory patches
and checks. For the inspected `body` box sized `[2.0, 4.0, 6.0]`, this writes the
revised native, independently reopened OBJ and receipt without intermediate JSON
files or a subprocess wrapper:

```python
from pathlib import Path
import mesh

report = mesh.patch_source(
    "original.mesh.json",
    [dict(step="body", path=["action", "size", 0], expected=2.0, value=3.0)],
    binary=Path("target/release/mesh-cli"), out="delivery",
    reference=True, verify=True, receipt=True,
    checks={"components": 1, "volume": {"min": 71.999999, "max": 72.000001}},
    export_checks=mesh.simple_prism_checks(
        [(-1.5, -2.0), (1.5, -2.0), (1.5, 2.0), (-1.5, 2.0)],
        6.0, origin=(0, 0, -3.0), tolerance=1e-6),
)
print(report["paths"])
```

The API returns the same report as CLI `patch` and raises on a failed guard,
check, verification or publication. `verify=True` maps to `--verify-reopen`;
`receipt=True` maps to `--receipt`. Both default to false, `out` defaults to the
current directory and `reference` defaults to false (GPU). `binary` is required.
Optional `checks` and `export_checks` accept the same objects as their CLI JSON
files. The CLI calls this same publication implementation. Requested checks must
pass before files publish; the input native checkpoint is read only. Checkpoint
and export hashes are included in the returned receipt report, so callers need
not recompute them.

For an independent target retained inside the native checkpoint, use
`dimension_policy=descriptor` on the original delivery, then
`use_saved_target=True, target_values={"opening": new_width}` on a later patch.
Only explicitly declared dimensions change; model fields and target dimensions
remain separately authored. CLI equivalents are `--dimension-policy FILE
--retain-target` and `--use-saved-target --target opening=VALUE`.
`inspect --dimension-target` shows saved names and their revision. See
[dimension policy retention](dimension-policy.md#retain-a-target-in-the-native-checkpoint)
for compatibility, stale-target rejection and fresh-process verification.

For an existing single client:

```python
from mesh_source_edit import ProgramSourceDocument

doc = ProgramSourceDocument(client)
doc.load("original.mesh.json")
print(doc.inspect_steps("body"))
receipt = doc.edit_step("body", ["action", "size", 0], expected=2.0, value=3.25)
# Or doc.edit_steps([...], goals=[...]) for one multi-field transaction.
```

`edit_steps` captures one native program snapshot and its revision, validates all
patches locally, then checks the client's send generation under its send lock.
Any intervening request, including loading a different document at the same
revision, invalidates that snapshot. The helper never silently re-inspects,
retries or applies a patch to replacement source. After a timeout follow the
client's pending-response recovery contract; do not resubmit blindly.

The helper does not rewrite native checkpoint envelopes or alter the retained
program base, identity, parameters, other steps or history policy itself. The
kernel owns replacement behavior: downstream selections and output IDs regenerate
and references are revision-scoped. A failed expectation sends no mutation; a
native validation failure publishes no candidate. Successful replacement is one
normal revision, with the native operation's usual allocator and recovery rules.
`inspect_steps` returns copies and does not make later edits conditional on that
older read: each edit obtains its own snapshot and checks its authored expectations.


## Counted source selectors

For repeated literal coordinates or authored parameter coefficients, add `count`
to a patch and use JSON `null` (Python `None`) in its path to traverse each
member of an array. All other path elements are exact keys/indices. A selector
matches only values exactly equal to `expected`; `count` must match the positive
number of selected fields. It does not traverse object members, resolve parameter
expressions, compare evaluated coordinates or apply a tolerance.

For example, after inspecting a named indexed step, these patches change four
literal X coordinates and four authored X coefficients. Each has a separately
frozen target count:

```python
patches = [
    dict(step="shell", path=["action", "params", "positions", None, 0],
         expected=0.45, value=0.55, count=4),
    dict(step="shell", path=["action", "params", "positions", None, 0, "scale"],
         expected=0.45, value=0.55, count=4),
]
doc.edit_steps(patches)
```

These are examples of source fields, not a guarantee that any particular step has
these paths or counts. Inspect your source and author both expectations and counts
from its exact retained values. Use separate patches for negative coefficients.
Missing branches and different JSON types do not match; a wrong count rejects the
whole batch before mutation. Existing concrete paths remain strict: a missing
field is an error. Counted selectors and ordinary patches may be mixed, with at
most 128 expanded fields in total. Expanded duplicate or parent/child targets
reject. All selectors expand against the same snapshot used by the transaction's
revision and send-generation guards, so later patches cannot widen an earlier
selector's domain. CLI changed-field counts count expanded targets.

`doc.inspect_source()` provides the same compact discovery as CLI `inspect`:
identity, revision, parameters and step names/kinds, without checkpoint decoding.
Use `inspect_steps(name)` next to obtain a copy of the relevant source action.
Each editing call takes its own guarded snapshot; discovery is not a saved edit
transaction. For named parameters prefer `set_parameters` or `revise`.


## Physical checks before publication

Pass `--checks checks.json` for the same physical native measurement gates as
[mesh_measure](measure.md), and `--export-checks export-checks.json` for the
[ordinary authoring export checks](programs.md) (`landmarks`, `panels` or
`box_union`). Dimensions are metres at one metre per model unit. These gates reuse
`mesh_measure.measure` and `mesh_export_checks.check_export`; they reject failed
checks before any native, OBJ or receipt file is published. The input checkpoint
remains read only. The private editing session is discarded when a gate fails.
For example, `{"components":1,"volume":{"min":71.9,"max":72.1}}` checks a
single component's total signed volume, and `{"panels":{"tolerance":0.000001}}`
checks the exported triangles against the revised native face loops. Authored
landmarks or box-union expectations provide independent geometric targets.

Python callers can use `edit_steps(patches, verify=True)` (or `edit_step` with the
same option) to compare the resulting retained program with the intended patch.
`last_edit_evidence` holds the successful guarded program evidence; it is cleared
at the start of the next edit. This verification adds an inspection after native
commit; it does not add a second modeling transaction or roll back a committed
session if a faulty kernel returns inconsistent retained source. CLI publication
always waits for all requested verification and physical checks to pass.
