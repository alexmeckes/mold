# Compare retained revisions

Run from the workspace root with `PYTHONPATH=sdk/python` and an existing
`mesh-cli` binary. Compare an original ordinary native program with a later
revision of the same document:

```sh
PYTHONPATH=sdk/python python3 -m mesh compare-revisions --before ORIGINAL/native.mesh.json --after REVISED/revised-native.mesh.json --max-changes 32 --binary target/release/mesh-cli --reference
```

The Python entry point is `mesh.compare_revisions(before, after, max_changes=32,
binary="target/release/mesh-cli", reference=True)`. Both files are read-only and
are loaded in separate engine processes. `--reference` selects CPU reference
execution; omit it for GPU execution. The report records the selected executor,
file hashes, document identity and revisions. Unrelated documents, nonincreasing
revisions, malformed checkpoints and unsupported non-program sources reject.
Errors produce a nonzero CLI exit. An accepted comparison exits zero even when
fields differ; `ok` means the comparison completed.

## Read the changed fields

`program` compares the reopened retained program, including parameter values and
bounds, resources, steps and output definitions. `dimension_target` separately
compares the saved independent drawing descriptor. Each section provides
`changed`, `total_changes`, `changes` and `truncated`. A change's `path` is an
array of object keys and zero-based array indices relative to that section;
`kind` is `added`, `removed` or `replaced`. Presence flags distinguish a missing
field from a JSON null. `old` and `new` retain exact values when displayed.
An individual path or value larger than 4096 JSON bytes is replaced by its
`FIELD_omitted` flag and `FIELD_summary` (type, byte count and SHA-256). Inspect
that field in the source before claiming its precise content changed as intended.

Inspect the actual paths and old/new values to verify a claimed local edit.
For example, a dimension edit should expose its changed native parameter and
the corresponding independent drawing dimension. The comparison does not take
an expected change list or assert that the changes match your intent. Numeric
comparison preserves integer precision and distinguishes numeric types and
signed zero; it does not round coordinates or apply a tolerance.

`--max-changes` accepts 0 through 4096 and limits displayed changes separately
for each section. `total_changes` still counts all differences. If `truncated`
is true, increase the bound before claiming that only the displayed fields
changed; a zero limit is useful for counts alone.

The `dimension_target.before_stamp` and `after_stamp` report `present`,
`target_revision` and whether a saved drawing belongs to the loaded revision
(`current`). A valid stale target remains inspectable and is
reported as stale. Target descriptor equality does not imply freshness: a native
edit can advance the revision without updating the target. Review both stamps,
then use the guarded drawing edit routes to update intended target dimensions.

## Check a complete example

Follow the [two-box drawing example](README.md#draw-and-edit-named-dimensions),
then run:

```sh
PYTHONPATH=sdk/python python3 -m mesh compare-revisions --before ORIGINAL/native.mesh.json --after EDITED/revised-native.mesh.json --binary target/release/mesh-cli --reference
```

The retained `height` changes from `0.3` to `0.35` in the native parameter and
saved drawing dimension. The drawing edit also verifies the reopened delivered
OBJ against the revised physical target. For a supplied delivery, separately
run [`check-receipt`](delivery.md#check-an-existing-receipt) to match native/OBJ
bytes to its recorded receipt, and run the appropriate independent
[physical checks](measure.md), [surface checks](panel-check.md) or
[material interval probes](material-intervals.md) to assess its geometry.

This comparison covers retained program and drawing fields. It does not compare
every native history record or establish equality of `program_base`, rendered
appearance, topology, exported triangles or physical shape. Mesh summaries are
context, not independent geometric proof. Fresh engine loading validates each
checkpoint using the selected executor; it does not authenticate a delivery or
prove that the before/after pair implements an intended design change. Precise
documents and assembly sources use their own interfaces.
