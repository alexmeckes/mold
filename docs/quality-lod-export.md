# Quality-gated LOD GLB export

`export_quality_lod` derives the [quality LOD pipeline](quality-lod-pipeline.md)
once from the current ordinary document, encodes its accepted mesh as GLB and
runs the Rust GLB geometry and owned-export fidelity checks on those exact bytes
before publishing one file.
The source document, revision, history and request ledger remain unchanged.
Precise sessions reject this ordinary command.

```json
{"command":"export_quality_lod","expected_revision":1,"path":"artifacts/local/export/model.glb","options":{"pipeline":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{}}}
```

Create the parent directory first. Discover the typed options and response using
`describe_command` with `command_name: "export_quality_lod"`, or `schema`.
The complete response result includes `backend`, `document_id`, `revision`,
`document_changed: false`, `exported`, `path`, `bytes_written`, and `result`.
The nested result contains `pipeline`, optional `uv_quality`, `export_check`, `export_fidelity`, `export_failures` and
`ready`; binary bytes are Rust-only. `export_failures` distinguishes checker issues, drawn triangle
count, decoded triangle count and owned-export fidelity failures; `pipeline.status` retains the pipeline
outcome separately. A failed quality gate returns `ok: true`, `exported: false`,
`path: null` and zero bytes written. Invalid options, stale revisions and file
errors return command errors. `export_fidelity` is null when the pipeline rejects
before encoding; publication requires its `passed` field to be true.

Only a zero export pivot is supported so the GLB uses the assessed coordinate
frame. The general encoder can author external texture URIs, but this guarded
route's default mode rejects external image references and does not package textures.
Use [explicit embedded PNG inputs](#explicit-embedded-png-textures) for a
self-contained textured GLB. There are no report or texture sidecars.

Publication writes and synchronizes an exclusively created temporary file in
the destination directory, then atomically creates the destination with a hard
link. Existing paths, including dangling symlinks, are never overwritten. Owned
temporary-file cleanup is attempted on both failure and success.
This provides complete-file no-clobber publication; it does not promise directory
crash durability. Filesystems without hard-link support return a command error.
The export has no replay-ledger entry: repeating it at a written destination
fails. After an interrupted response, inspect the destination explicitly; use
`verify_quality_lod_export` to check candidate correspondence in an existing GLB.
The generic `verify_export` checks represented geometry only. The SDK never retries automatically.

Repair and reduction retain their separate stage budgets: `limits.max_evaluations`
is per stage, excluding preflights and the final original-source inspection.
Acceptance requires the pipeline gates, the GLB represented-geometry check,
exact drawn and decoded triangle counts, and owned-export fidelity. Rust compares
decoded positions, normals, generated per-material tangent vec4s, UV0, UV1 and
colors against the accepted candidate using exact f32 bits, together with tangent
compatibility markers, authored PBR properties, texture references, material
assignments and the owned scene layout. The typed `export_fidelity` report records
`passed`, `scope`,
`checked_triangles`, `checked_corners`, `checked_images`, mismatch counts for `position`, `normal`,
`tangent`, `tangent_space`, `texcoord_0`, `texcoord_1`, `color_0`, `material`,
`material_properties`, `texture_contents` and `structure`, and at most
16 witnesses. Attribute value counts measure mismatched corner vectors;
missing channels, accessor counts, material assignments and scene layout produce
separate check failures. Witnesses name the reason and primitive-local triangle
and corner; non-corner failures use zero for those indices. Sources are bounded
to 2,048 vertices, 4,096 faces and 250,000 face corners, in addition to the
existing GLB byte, accessor and decoded-triangle bounds.
Tangent expectations use the same MikkTSpace reference algorithm as the encoder,
while actual tangent values are independently decoded from the BIN chunk. This
checks serialization fidelity; it does not independently certify the MikkTSpace
algorithm. Each material primitive must retain its `MIKKTSPACE` or
`ORTHOGONAL_FALLBACK` compatibility marker.
Material checks cover authored `baseColorFactor`, `metallicFactor`,
`roughnessFactor`, `doubleSided`, inferred or explicit `alphaMode` and
`alphaCutoff` semantics. Without an override, base-color or vertex-color alpha
below one selects `BLEND`; otherwise it selects `OPAQUE`. Only explicit `MASK`
emits the authored cutoff. Authored texture references are checked through each
material descriptor's texture index, `texture.source`, image `uri` and `texCoord`;
added samplers, transforms or render properties reject. The external-reference
mode does not read image pixels and the guarded route rejects external image URIs.
The explicit embedded mode below validates PNGs and checks their exact bytes and
owned packaging. This is a check of this exporter's owned layout, not a generic
GLB importer.
Original-reference quality and protected attributes are assessed on the derived
mesh. Surface quality uses finite samples (`sampled_not_certified`); acceptance does not certify
visual finish, texture appearance or analytic surface fidelity.

## Reproduce the frozen-source export

With the release CLI and `attribute_review_import` example built, run
`python3 scripts/review_quality_lod_export.py` from the workspace root. The
driver loads each archived source once and exports directly to a new local
directory. It independently checks the saved GLB using Rust `verify_export`,
compares that report with the pre-write check, and verifies the source is unchanged.
Read `accepted` and `exported`; process success means reports were produced.

See the recorded results (`artifacts/quality-lod-export/README.md`, archived) for policies,
source and file hashes, and verification scope.

## Optional final-candidate UV quality gate

Set `options.uv_quality` alongside `pipeline` and `export` to an explicit
[UV quality policy](uv-quality.md). For example:

```json
{"channel":0,"texture_size":[1024,1024],"limits":{"maximum_overlap_pairs":0,"maximum_degenerate_triangles":0},"hotspot_limit":16}
```

Both `export_quality_lod` and `verify_quality_lod_export` assess the whole final
accepted pipeline candidate, including every face, before encoding or checking
GLB bytes. This is a candidate UV assessment, not an assessment of the source
selection or decoded GLB UVs. The existing exact owned-export fidelity check
continues to check serialized UV correspondence.

The optional `result.uv_quality` retains the Rust assessment, including its
options, checks, witnesses and authoritative `passed` value. It is null or absent
when no policy was supplied or the pipeline rejected. A failed UV policy adds
`"uv_quality"` to `export_failures`, leaves `export_check` and `export_fidelity`
null, and blocks publication or verification with `ready`/`verified: false`.
Malformed policies and unsupported candidate UV inputs return command errors.
Omitting this option preserves the existing export gates.

Python passes the native policy unchanged in `options`. Both SDK file helpers
require the requested policy's passing report before accepting a successful
publication or verification response; they perform no UV measurements or file
I/O. Focused transport coverage runs with
`python3 scripts/test_mesh_quality_export_uv.py`.

## Optional flip-first repair

Set `options.pipeline.triangle_repair` to `{}` to run count-preserving triangle
flips before collapse repair and reduction. Omission preserves existing behavior.
`max_flips` defaults to 32 (0..=256); `max_attempts` defaults to 256 (0..=4096).
The stage inherits the pipeline's exact `limits`; its best-effort output feeds
collapse repair. The pipeline result retains the full optional `triangle_repair`
report. Export still requires exact target count, quality and protected attributes
against the original source, and the existing Rust export checks.
See the [pipeline example and focused driver](quality-lod-pipeline.md).

The [frozen-panel driver](../scripts/review_flip_quality_pipeline.py) also requires
the owned fidelity gate to pass with two checked triangles, six checked corners
and zero mismatches, retaining its full report without changing source or limits.
The fidelity evidence (`artifacts/glb-fidelity/README.md`, archived) records that run and
the deliberate corruption tests.

The tangent and PBR fidelity evidence (`artifacts/tangent-pbr-fidelity/README.md`, archived)
records the expanded gate and its focused corruption checks.

## Explicit embedded PNG textures

Supply optional `texture_files` on the JSONL request, alongside `options`, mapping
each exact authored `TextureReference.uri` to a local PNG path. For example:
`"texture_files":{"textures/albedo.png":"artifacts/local/albedo.png"}`. Paths
resolve from the CLI working directory. URI keys are identifiers: Rust never
fetches them or uses network access. The nonempty map must exactly cover the
used texture URI set; missing or extra keys reject. Omission or an empty map
preserves the external-reference route and its guarded rejection.

Inputs must be regular files: at most 16 URI inputs, 8 MiB per file and 32 MiB total.
Rust validates static PNGs, at most 4096 pixels per side and 33,554,432 decoded
pixels total. Byte and pixel budgets count every URI input, including identical
PNG payloads; only encoded storage is deduplicated. The revision guard runs before file I/O. Explicit file read errors
occur before quality derivation. Validation or export failures publish no file
and leave source/history unchanged; accepted publication remains atomic and
refuses existing paths. The GLB embeds images in BIN buffer views with
`image/png` MIME types and no image URIs. Fidelity checks exact original PNG
bytes, image ranges and bindings; `checked_images` and `texture_contents` report
that scope. `checked_images` counts unique expected compressed PNG payloads for
which a bounded image range was resolved and checked, including attempts whose
bytes mismatched. It does not establish visual correctness or texture appearance.

Python passes the mapping without opening files:
`export_quality_lod(client, path, options, expected_revision=revision, texture_files={"textures/albedo.png": "local/albedo.png"})`.
Focused checks are `cargo test --locked --release -p mesh-cli --test textured_quality_export`
and `python3 scripts/test_mesh_quality_export.py`; both use CPU/reference or transport checks.

Create a fresh output directory before running this complete reference-session
example from the workspace root. It uses a retained PNG as an explicit local input:

```sh
mkdir -p artifacts/local/textured-export-example
target/release/mesh-cli run --reference <<'JSONL'
{"command":"apply","request_id":"textured-box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]}
{"command":"export_quality_lod","expected_revision":1,"path":"artifacts/local/textured-export-example/box.glb","texture_files":{"textures/panel.png":"artifacts/modular-game-assets/verified/panel.png"},"options":{"pipeline":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{"materials":{"0":{"base_color":[1,1,1,1],"metallic":0,"roughness":0.5,"double_sided":false,"alpha_mode":"OPAQUE","alpha_cutoff":0.5,"base_color_texture":{"uri":"textures/panel.png","tex_coord":0},"metallic_roughness_texture":null,"normal_texture":null}}}}}
JSONL
```

The output path must not already exist. The retained input is read without modification.
For the complete CPU reference workflow with source checks, run
`PYTHONPATH=sdk/python python3 scripts/review_textured_quality_export.py` after
building the release CLI and `attribute_review_import` example. It writes fresh
local evidence; see embedded PNG export evidence (`artifacts/embedded-png-export/README.md`, archived).

## Verify an existing quality GLB

`verify_quality_lod_export` rederives the accepted candidate from the current
ordinary source and the same native `{pipeline, export, optional uv_quality}` options, then checks
actual saved file bytes using both Rust represented-geometry and owned-export
fidelity checks. It does not call the encoder to replace or repair the file.
Discover the exact envelope first:

```jsonl
{"command":"describe_command","command_name":"verify_quality_lod_export"}
{"command":"verify_quality_lod_export","expected_revision":1,"path":"artifacts/local/export/model.glb","options":{"pipeline":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{}}}
```

Run the verification request in the source session used by the first export
example, after that export succeeds. Optional explicit `texture_files` has the
same exact URI mapping and PNG limits as export. Rust checks the revision before
file I/O. Saved GLB input must be a regular file bounded to 64 MiB. No files,
source geometry, revisions, history or replay-ledger entries are written.
Precise sessions reject this ordinary command.

The response includes `backend: "cpu-asset-derivation"`, `document_id`, `revision`,
`document_changed: false`, `read_only: true`, `verified`, `path`, `bytes_read` and
`result={pipeline, optional uv_quality, export_check, export_fidelity, verified, export_failures}`.
Both `verified` fields agree. Success requires an accepted pipeline, passing
geometry and fidelity reports, a passing UV report when requested, no export
failures and nonzero bytes read.
A rejected pipeline returns `verified: false` with null export checks. Well-formed
owned GLBs with content mismatches return structured verification failure;
malformed or unsupported files, invalid parameters, stale revisions and file
access errors are command errors.
The SDK propagates errors and never resubmits automatically.

This certifies correspondence to the supplied source, options and explicit PNG
inputs now. It does not certify historical provenance or rendered appearance.
Generic `verify_export` remains a geometry diagnostic and does not establish
candidate attributes or embedded texture correspondence.

Python uses `mesh.verify_quality_lod_export(client, path, options,
expected_revision=revision, texture_files=texture_files)` without file I/O.
The [saved-file review driver](../scripts/review_saved_quality_export.py) records
fresh CPU reference evidence; see the saved GLB fidelity record (`artifacts/saved-glb-fidelity/README.md`, archived).
Transport checks run with `python3 scripts/test_mesh_quality_export_verify.py`.
