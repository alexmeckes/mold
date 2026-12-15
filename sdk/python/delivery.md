# Save and verify a delivery

`mesh_delivery.deliver` saves an editable ordinary document or local-part asset,
reopens that staged native file in a **fresh mesh-cli process**, and requires
unchanged native geometry and byte-identical re-export before publishing files.
It uses the live `mesh_kernel.Client`'s exact binary and reference/GPU choice;
there is no second binary or executor to accidentally mismatch. Python's standard
library is sufficient. Run from the workspace root with `PYTHONPATH=sdk/python`.
Build the binary as described in the [SDK introduction](README.md) first.

```python
from mesh_kernel import Client
from mesh_profile import ProfileDocument, Sketch, Rectangle
from mesh_delivery import deliver

with Client("target/release/mesh-cli", reference=True) as client:
    ProfileDocument(client).build(Sketch(Rectangle((0.3, 0.2))), 0.05)
    evidence = deliver(client, "artifacts/local/my-delivery", format="glb")
    print(evidence)
```

Choose a new destination whose parent already exists. The resulting
`my-delivery/verified/` contains `model.mesh`, `model.glb`, and `evidence.json`. `evidence` is the same JSON-compatible dictionary returned by the
function. The native save retains editable programs, parameter bindings, and
history; it does not bake or retire history. The live session is unchanged.
Keep the client idle while delivering. Omit `reference=True` to use GPU execution;
GPU rejection does not switch to reference execution.

Use `kind="asset"` with a live asset session, such as the result of
[`Layout.build`](README.md). Native assets currently export GLB only. No asset
flattening or OBJ conversion is performed. For ordinary triangle OBJ, explicitly
provide the authored conversion:

```python
evidence = deliver(client, "artifacts/local/my-obj", format="obj",
                   metres_per_model_unit=0.001)  # model coordinates are millimetres
```

OBJ contains the kernel's actual triangles and metre coordinates. GLB requires
native model coordinates already authored in metres; omit the scale argument.
The kernel's GLB root transform maps native Z-up coordinates to glTF Y-up.
The helper accepts no export options, precision conversion or alternate modes.
Precise documents are outside this ordinary/asset interface.

## Revise a saved native source

Reopen, update named parameters in **one atomic native batch**, and produce a new
verified delivery with one command (substitute controls actually defined by your
source):

```sh
PYTHONPATH=sdk/python python3 -m mesh_delivery --binary target/release/mesh-cli --reference --kind document --source artifacts/local/my-delivery/verified/model.mesh --out artifacts/local/my-revision --format glb --set width=0.4 --set height=0.06
```

Use `--kind asset` for shared asset parameters. Omit `--set` to verify and export an
unchanged source. OBJ additionally requires `--format obj
--metres-per-model-unit 0.001`. Omit `--reference` to request GPU execution.
The command prints evidence JSON on success; errors print JSON to stderr and exit
nonzero. The source file is never written. Invalid or unknown controls reject;
there is no retry, tolerance relaxation, baking or alternate-mode attempt.

## What the evidence establishes

Every success records binary SHA-256, selected backend/adapter, revision, native
and export hashes, native geometry equality and reproducible export bytes. These
are checks of the saved revision, not a prediction about future parameter values.
Native reopening performs the kernel's own checkpoint validation and replay.

For ordinary documents, `measurements` copies the native `inspect.mesh` bounds,
vertex/edge/face/triangle/component counts, boundary-edge and boundary-loop
counts, Euler characteristic, surface area and signed volume. For example, a
connected open disk should have `components == 1`, `boundary_loop_count == 1`
and `euler_characteristic == 1`. A connected closed torus should give 1, 0 and
0 for those same fields. These measurements remain in **native model units**, even for
scaled OBJ; area and volume have squared and cubed model units. A null signed
volume means the native report did not provide one. Zero boundary edges is a
native boundary observation, not an independent orientation or manifold proof.

For assets, the comparison uses the full native resolved assembly (source meshes,
attributes, placements and sockets). Measurements include per-instance and total
Z-up world bounds, plus drawn triangle counts. Bounds apply the native resolved
frames to the actual source vertices using Python f64 arithmetic; they describe
that represented assembly and are not an exact simulation of GPU f32 arithmetic.
Triangle counts come from actual exported GLB primitive accessors and include
instance multiplicity. They are not the number of source mesh resources. Asset
closure, orientation and signed volume are not measured or claimed. Intersections
between independent parts remain possible.

Reproducibility does not establish visual quality, game-target suitability,
clearance, silhouette, shading quality, or fidelity to an unstated brief. Perform
any task-specific visual and geometric review separately.

## Failure and recovery

An existing destination is rejected before writing anything; original files are
never overwritten. A newly reserved destination contains `.partial/` while work
is in progress. Only a completed comparison publishes `verified/` and its success
evidence. On failure, `DeliveryError.directory` identifies the destination;
`failure.json` records the failed step and diagnostic, and `.partial/` retains
any native/export files produced. No failed attempt is labeled verified. Outputs
are limited to one native file, at most two exports and JSON evidence/diagnostics;
file sizes follow the kernel's existing resource bounds.

Use another fresh destination for a later deliberate attempt. A timeout never
retries the pending request: recover it explicitly through the existing
[`Client.recover`](README.md) API before further live-session work. Failures in
the fresh verification process close that process. Binary changes, backend
changes, native differences and export byte differences all fail verification;
no tolerance-based fallback is used. The temporary second export is removed on
success after comparison; its bytes have the recorded export hash.

## Receipts for ordinary build and revise

`mesh_author.build(..., receipt=True)` and `mesh_author.revise(..., receipt=True)`
optionally publish a JSON receipt beside their native and OBJ outputs. The shell
interface exposes the same option as `python3 -m mesh_solid_cli build --receipt`
and `revise --receipt`. The default remains two files and unchanged permissions.
No source or unrelated file is modified, and no files are made read-only.

Build names the receipt `original-receipt.json`; revise names it
`revised-receipt.json`. The receipt is the returned report serialized as JSON,
including backend, document identity, revision, units and any requested native
checks, export checks, reopen verification and verified edit evidence.
`delivery_receipt.schema` is `mesh_author_delivery_v1`;
`delivery_receipt.sha256.native` and `.obj` hash the exact published bytes, and
`delivery_receipt.expected_filenames` names all three files. `paths.receipt`
locates the receipt. Missing verification evidence means that verification was
not requested; `receipt=True` does not enable it. Use `verify=True` or shell
`--verify-reopen` for independent native reopening and byte comparison.

All three files are staged before publication. Each final pathname is created
without replacement; any collision or publication failure rolls back files
created by that attempt, preserving existing files. This includes a collision
on the last (receipt) pathname and concurrent attempts using the same names.
Readers may briefly observe a subset during publication: this is rollback-safe
publication, not a filesystem-wide atomic snapshot. Treat the receipt, published
last, as the completion marker and verify its hashes when consuming files.

### Check an existing receipt

Use `PYTHONPATH=sdk/python python3 -m mesh check-receipt --receipt
DIRECTORY/original-receipt.json` (or `revised-receipt.json`), or call
`mesh.check_delivery_receipt(path)`. Supported records are
`mesh_author_delivery_v1` and revised `mesh_source_edit_delivery_v1` receipts
with successful fresh-process reopen and OBJ topology evidence. Optional native
and export checks must record success; their identities and reopen export hashes
must agree. The result summarizes that recorded evidence and any recorded edit
locality, alongside actual and recorded SHA-256 values.

Verified drawing revisions with a current original saved target record
`edit_receipt.drawing_changes`; the checker exposes it as
`recorded_edit_locality.drawing_changes`. It includes before/after target digests,
the exact total change count and up to eight changed fields (with omission
digests for large values). Check `truncated`; absent evidence does not establish
that the drawing stayed unchanged, and stale or missing original targets omit
this record. [`compare-revisions`](revision-compare.md) independently reopens
both native sources and reports their actual retained changes and target stamps.

The checker opens only the expected native/OBJ siblings beside the supplied
receipt, so the three files may be moved together; historical directory paths
are never followed. It rejects renamed siblings, links, special files, missing
files and malformed evidence. Reads are bounded to 32 MiB per receipt, one million
JSON nodes, 64 nesting levels and 1 GiB per delivery file. Digest mismatches return
`ok: false`; the CLI exits nonzero for mismatches and invalid records.

This is a read-only digest match against a supplied unsigned record. No engine
calls, geometry checks or native reopen run now, and this cannot authenticate a
receipt that was modified together with its recorded hashes. The reported receipt
hash lets callers identify the exact record they consulted. Existing large
receipts remain unchanged.

When present, `export_checks.self_intersections` records a bounded check with
`scope: "exported_obj_triangles"`. The receipt checker preserves that scope in
`recorded_checks.exports`; its ordinary `recorded_topology` evidence does not
imply triangle intersection checking. See [triangle contact checks](intersections.md)
for automatic verified rectangular-section evidence and explicit opt-in delivery.
