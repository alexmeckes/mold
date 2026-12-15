# Rust geometry checks

The Rust export checks in `mesh-model::export_checks` audit represented
binary64 coordinates and indexed triangles. An OBJ audit uses the actual
world-space exported triangle file. The reader validates records, face indices
and coordinate bounds before geometric checks. The coordinates retain their
exported precision and the triangle indices retain their original topology.

`mesh-cli verify-export` reads one JSON request from standard input and
returns one response envelope. The JSONL `verify_export` command accepts the
same request under `request`. Both run read-only CPU geometry diagnostics.
The standalone command runs independently of a document session. The SDK uses
the active client where available and can run the standalone command with that client's
pinned executable for larger requests. For SDK use outside a client, set
`MESH_GEOMETRY_BINARY` to a current `mesh-cli` build, or use the repository
release build at `target/release/mesh-cli`.

```sh
printf '%s\n' '{"checker":"obj","path":"artifacts/local/example.obj","options":{"expected":{"topology":{"closed":true}}}}' |
  target/release/mesh-cli verify-export
```

For OBJ checkers, supply one `path` or an inline `mesh` with XYZ `positions` and
zero-based `triangles`. `glb` requires a file path. `field` takes
`options.snapshot` and optional `options.max_error`; `assembly` takes
`options.decoded`, `options.specification`, and `options.measurements`. Those two
checks accept supplied evidence without opening or identifying a live document.
Use `describe_command` for `verify_export` to list each checker's option fields.
A triangle limit above the unsigned 64-bit range uses an exact decimal string
in the assembly specification field `max_triangles.integer`.
The success envelope includes
`result.executor = "cpu_export_diagnostic"`, `result.read_only = true`,
`result.published = false` and the checker-specific `result.report`.
The Rust `export_checks::check_glb_bytes` entry point applies the same bounded
GLB decoder and represented-geometry checks to an in-memory byte slice.
[Quality-gated LOD export](quality-lod-export.md) uses it before writing a file.
The separate typed `export_checks::check_owned_glb_fidelity` gate compares those
bytes with the accepted candidate: exact f32 position, normal, generated per-material
tangent vec4, UV0, UV1 and color bits, tangent compatibility markers, authored
PBR factors/alpha semantics and exact texture URI references/UV sets, material assignments and the owned scene layout. Its `export_fidelity`
report retains checked triangle/corner counts, categorized mismatch counts and
at most 16 witnesses. Publication requires `passed: true`; a pipeline rejection
has no fidelity report. This owned-export check is not a generic GLB importer
and its external-reference mode excludes texture pixels and packaging. Texture descriptor indices, source-image
mappings, URIs and `texCoord` are checked; added sampler/transform/render properties reject. Tangent expectations share the encoder's
MikkTSpace reference algorithm; actual BIN values are decoded independently, so
this verifies serialization fidelity rather than independently certifying that
algorithm. See the [export contract](quality-lod-export.md) for PBR and alpha semantics.
The generic `check_glb_bytes` diagnostic alone does not establish this attribute
correspondence. The explicit quality-export `texture_files` mode embeds validated static PNGs;
its owned fidelity gate checks exact PNG bytes, bindings and buffer-view packaging,
with `checked_images` and `texture_contents` counters. It does not certify visual
correctness. The generic check does not establish image-content correspondence.

For an existing quality GLB, use the distinct JSONL
`verify_quality_lod_export` command and Python helper of the same name. It
rederives the candidate from the current revision and supplied `{pipeline, export}`
options, then audits actual saved bytes, including explicit embedded PNG inputs
when provided. It is read-only and revision-guarded before file I/O. Both outer
and nested `verified` must be true; the generic `verify_export` geometry report
does not certify candidate attributes or texture contents. See the
[saved-file contract](quality-lod-export.md#verify-an-existing-quality-glb) for
bounds, failure handling and the distinction from provenance and visual review.

An authored expectation can fail inside a successful transport response.
Check `result.report.ok` for the audit outcome where the report defines it.
Malformed or over-budget requests can instead produce an error envelope.
Standalone input is limited to 64 MiB. JSONL uses the session's 1 MiB
request limit. Duplicate fields and integer tokens outside the 64-bit
range that cannot be represented exactly as binary64 reject at the
verification transport boundary. Individual checkers enforce the precision
and range rules of their own fields. The bounded JSON decoder limits nesting to
128 and rejects invalid Unicode scalar sequences, including in ignored GLB
metadata. Some documents accepted by the former Python JSON decoder therefore
reject before geometry evaluation.

Floating diagnostics follow the tested CPython 3.14 oracle's summation and norm
rules. Older Python versions can differ in the last bit of these diagnostics;
exact rational predicates and authored tolerances are retained.

| Checker | Evidence and scope |
| --- | --- |
| `read_obj`, `obj`, `landmarks` | Indexed triangles, topology and geometric summary, or nearest used-vertex correspondence. [OBJ checks](../sdk/python/obj-check.md) |
| `self_intersections` | Exact represented triangle contact classification under the shared indexed boundary rules. [Triangle contacts](../sdk/python/intersections.md) |
| `positive_volume` | Positive exact net signed volume. This necessary orientation condition is used alongside closed topology and contact evidence in handoff. |
| `panels` | Correspondence to authored cage loops, including projected coverage and winding. [Panel checks](../sdk/python/panel-check.md) |
| `box_union`, `box_difference` | Finite bidirectional surface samples and winding. Optional grid-panel correspondence applies to exposed compressed-grid rectangles. [Box checks](../sdk/python/box-check.md) |
| `extruded_profile`, `plane_capped_profile` | Authored profile correspondence and represented boundary coverage, with profile-specific geometry and precision rules. [Rectangular profiles](../sdk/python/dimension-policy.md) and [plane-capped profiles](../sdk/python/plane-capped-profiles.md) |
| `material_intervals`, `material_intervals_batched` | Exact axis-line depth and orientation along named probes of a closed, consistently oriented OBJ. [Material intervals](../sdk/python/material-intervals.md) |
| `glb` | Bounded static GLB decoding, hierarchy transforms, exact position seam identification, drawn-instance topology and signed component volumes. [GLB inspection](../sdk/python/glb-check.md) |
| `field` | Seven correspondence probes per represented sampled-field triangle, with native UV/output provenance and an optional error gate. This is sampled evidence, not a surface error certificate. [Field inspection](../sdk/python/field-check.md) |
| `assembly` | Named drawn instance correspondence, expected or retained native bounds, signed axial distances, optional outward checks and a drawn triangle limit. |

The OBJ reader bounds input at 32 MiB, 16 KiB per line, 250,000 positions,
250,000 triangles and 500,000 combined UV and normal records. Position and
attribute coordinates have absolute value at most `1e90`. Individual
checkers have smaller work budgets. For example, the contact audit accepts
1 to 1,000 triangles and at most 100,000 exact candidates. Material intervals
allow 32 legacy or 1,024 batched probes and at most 100,000 triangles.
The full request shares limits of 2,000,000 probe-triangle tests, 20,000
exact triangle candidates, 100,000 boundary fan sector tests and 4,096
expected intervals across all batches. A `probe_order` array can
specify the exact permutation of probe names for ordered batch evidence.
The Python adapter passes authored order explicitly. Native map order applies
when that field is omitted.

The separate JSONL `measure_geometry` command evaluates a specification
against the active ordinary document. It requires `expected_document_id`
and `expected_revision` and evaluates the native inspection and each ray or
nearest query at that identity. `metres_per_model_unit` supplies the positive
unit conversion for positions, distances and signed volume.
`sample_order` can specify the exact permutation of sample names.
The command retains native hit identity and approximation flags, and returns
structured `measurement_failed` diagnostics for authored gate failures.
The SDK's optional snapshot supplies only the expected identity. The native
document supplies the measurement evidence. [Measurement policy](../sdk/python/measure.md)

The SDK keeps authoring, policy validation and delivery orchestration in
Python and calls Rust for verification. The frozen implementations under
`scripts/oracles/python_export_checks` serve independent differential tests.
Use a current CLI for the integration suite.

```sh
python3 scripts/test_mesh_rust_checks.py
```
