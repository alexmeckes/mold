# Character APIs and editable state

Character tools extend the existing Rust/JSONL interfaces. Optimization is paused.
Mesh edits use CPU planning/validation and the configured recipe executor, including
actual GPU construction when selected. Derived subdivision, multiresolution,
skinning, diagnostics and export are explicitly CPU utilities.

## Mesh operations

Discover `character_shape`, `quad_rotate_edge`, `retopo_draw_quad`,
`retopo_extrude_quad`, `retopo_relax`, `retopo_strip`, `retopo_bridge`, `retopo_patch`
`remesh_triangles`, `surface_trace`, `curve_sculpt`, `arap_deform` and
`quad_junction`, `surface_offset_band`, `irregular_quad_fill`, `remesh_density` and
`volume_arap`, `quad_patch_replace`, `quad_inset_band`, `quad_strip_remove`,
`extrude_curved_region`, `quad_region_inset`, `fit_loop_curve`,
`extrude_normal_region`, `inset_curved_region`, `fit_patch_boundary`,
`fit_edge_chain`, `solved_quad_junction`, `partial_quad_strip_remove`,
`partial_quad_strip_insert`, `solved_partial_quad_strip_insert`,
`solved_partial_quad_strip_remove` and `quad_pole_relocate` with
`describe_operation` and `schema`.
All use normal preview/commit, replay, undo/redo and native persistence.

`character_shape` takes a main vertex selection, optional separate seed and pin
selections, disjoint mask groups and tagged shape parameters. Its program equivalent
uses count-checked vertex `Target`s and scalar controls; all selections resolve again
on regeneration. A stroke's `seed_index` indexes the sorted, resolved seed target,
not a persistent global vertex ID. Prefer a single exactly-one seed target for
landmark-local strokes. Symmetry is an explicit parameter retained in each editable
step, reconstructed on replay; unrelated later operations do not automatically obey it.

The quad rotation and attached retopology extrusion wrappers take an exactly-one
edge target. Retopology relaxation takes vertices. Independent quad drawing is a
program constructor `retopo_draw_quad` rather than a selection edit. Reference
surfaces are explicit immutable mesh snapshots with authorized reference face IDs;
those IDs belong to the embedded mesh. Use small reference patches and inspect
projection diagnostics before choosing between nearby layers.

The [stylized character workflow](character-workflow.md) exercises these layers.
See [shaping](character-shaping.md), [topology and detail](character-topology.md),
[skinning](character-skinning.md) and the [agent guide](agent-guide.md).

Connected [retopology](character-retopology.md) uses edge targets and scalar controls.
The bridge has a separate count-checked `second` edge target; strips and patches
retain the entire selected boundary. [Triangle remeshing](character-remesh.md)
uses a main face target and optional separate `pins` vertex target (at most 256 in
programs). Every secondary target resolves again on regeneration. These four
mutations require native capability `organic_character_tools_v1`.
The [runnable strip program](examples/organic-character.jsonl) demonstrates semantic
selection and parameter regeneration.

[Anatomy tools](anatomy-modeling-plan.md) add ordered triangle corridors, curve
brushes, bounded hard-handle ARAP and authored 3/5-pole quad patches. Route entries
are separate exactly-one-face targets; handles, pins and masks are separate vertex
targets. All resolve again on replay. Native capability is
`anatomy_modeling_tools_v1`; see the [runnable program](examples/anatomy-modeling.jsonl).

[Curved region tools](curved-character-modeling-plan.md) add attached cap extrusion,
authored multi-face support rings and contour fitting. Their source targets are
faces for extrusion/inset and edges for fitting. Curve landmarks address exact
represented positions in the current cage; update them when upstream parameters
move their source vertices. The feature guides describe each native capability.

[Local quad tools](local-quad-contour-modeling.md) add open-chain contour fitting,
solved preset pole layouts and partial support-row removal. Chain fitting takes an
edge target and an optional separately resolved vertex deformation region. The
other two take face targets. Solved junctions fix their boundary; partial removal
accepts authored endpoint transitions or one generated five-by-four template and
certifies the complete replacement's represented surface-distance bound.
[Local quad detail](local-quad-detail.md) adds a solved two-quad insertion template
and an explicit one-step pole-pair relocation. Insertion consumes faces; relocation
consumes exactly one edge. Their guides specify independent native guards.

## Read-only derived surfaces

The JSONL request is `character_surface` with an `expected_revision` and nested
`request`. The response identifies `cpu-derived-surface`, document/revision and
`result`. It never publishes geometry or increments the cage revision.

| Nested kind | Inputs and result |
| --- | --- |
| `inspect_surface_trace` | Face `selection` and named-face corridor `params`; returns unfolded face-owned intervals and path length |
| `inspect_arap` | Vertex `selection`, optional `pins`, named `handles` and solver `params`; returns convergence, energy and represented-output diagnostics |
| `soft_selection` | Named vertex `selection`, named `seeds`, radius and falloff; returns raw graph-distance weights |
| `symmetry_mapping` | Named vertex `selection`, plane and tolerance; returns current vertex pairs |
| `subdivision` | `levels`; returns both unchanged `cage` and derived `mesh` |
| `new_multires` | `levels`; returns a serialized `hierarchy` |
| `sculpt_multires` | Hierarchy, level and level-scoped shape selections/parameters; accumulates validated residuals while retaining the coarse cage |
| `set_detail` | Hierarchy, level, derived vertex and displacement; returns privately validated updated hierarchy |
| `evaluate_multires` | Hierarchy; returns evaluation |
| `rebuild_multires` | Hierarchy; explicitly rebuilds against the current compatible cage |
| `transport_detail` | Hierarchy; rotates detail through local frames onto the current same-topology cage; returns `hierarchy` |
| `reproject_detail` | Hierarchy, `levels`, `target_level`, explicit evaluated-source `source_faces`, `max_distance`; fits current replacement cage and returns `reprojection` with hierarchy and distance diagnostics |
| `inspect_remesh` | Named face `selection`, optional named vertex `pins`, reference and remesh `params`; returns predicted `report` without executing or publishing |
| `inspect_projection` | Reference snapshot and points; returns hit/facet/barycentric diagnostics |
| `save_multires`, `load_multires` | Path and, for save, hierarchy; validated JSON persistence |

For example, after inspecting the current revision:

```json
{"command":"character_surface","expected_revision":1,"request":{"kind":"subdivision","levels":1}}
```

Multiresolution vertex IDs belong to an evaluated hierarchy level. Obtain them from
that evaluation and keep the matching hierarchy. The current document cage must
equal the hierarchy cage before editing/evaluation; position edits require explicit
rebuild, and incompatible topology/fields reject. Detail residuals are world-space
vectors. `transport_detail` explicitly transports fixed-topology detail; `reproject_detail`
explicitly fits onto replacement topology. Neither runs implicitly after an edit.

## Skinning and morphs

The JSONL request `character` takes `expected_revision` and a nested `request`.
Responses identify `cpu-derived-character`, the source revision and `result`.

| Nested kind | Purpose |
| --- | --- |
| `bind` | Bones plus influence sets create a guarded character definition |
| `validate`, `rebind` | Check a definition, or explicitly rebind compatible source correspondence |
| `edit_weights` | Replace selected ordered-vertex influence sets with normalized weights |
| `paint_weights`, `smooth_weights`, `mirror_weights` | Definition plus typed `params`; returns updated definition with explicit normalization and locked bones |
| `corrective_from_pose` | Definition, pose and `params` containing absolute posed targets and solve bounds; returns `correction` with definition, reconstruction error, condition number and pose diagnostics |
| `transfer_weights` | Transfer from an explicit source mesh/revision/definition onto the current cage |
| `set_morph`, `set_clips` | Replace/add sparse morphs, or replace authored STEP clips |
| `pose`, `sample_clip` | Return derived triangle geometry, fields and deformation diagnostics |
| `export_glb` | Export real skin joints/weights, inverse binds, morphs and STEP animation |
| `save`, `load` | Validate and persist an explicit character definition JSON |

Weights and morph indices address vertices in ascending source VertexId order.
The definition records source revision, topology and rest-content fingerprints;
validate before indexing or exporting. Every definition change returns a new value
and leaves the input and document unchanged. To maintain an editable asset, save the
native cage/program and its character definition together. Save multiresolution
state separately when present. These definitions are explicit API values, not hidden
session state or additional fields silently injected into a native checkpoint.

Save/load commands require an existing parent directory and validate before writing
or returning state. Source edits require explicit rebind or transfer as applicable;
loading a definition against a different revision does not automatically repair it.
For supported compatible revision changes, read its saved JSON and submit it through
`rebind`. The API preserves complete u64 values; clients must parse them losslessly.

The existing JSONL request limit remains 1 MiB, including embedded reference meshes,
hierarchies and definitions. Rust geometry budgets do not override that transport
limit. File loads are bounded to 64 MiB and return explicit values; they do not create
server-side handles that bypass the request limit. Use smaller reference patches or
the Rust API when a valid derived value is too large to submit as one JSONL request.

Pose diagnostics inspect sampled represented triangles at an explicit pose. They
do not certify continuous motion, self-contact avoidance between keys, anatomical
quality or a particular deformation model's suitability for every joint.

The [facial tools](facial-modeling-plan.md) add explicit surface-distance bands,
authored quad disks, vertex density fields and closed-component volume handles.
Density and volume have read-only `character_surface` diagnostics named
`inspect_density_remesh` and `inspect_volume_arap`, with `density_remesh_report`
and `volume_arap_report` schemas. Reports are CPU-derived and require the current
revision. The native guard covers current programs, history and abandoned requests.
