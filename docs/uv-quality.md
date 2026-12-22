# Explicit UV quality policies

`assess_uv_quality` measures a named ordinary-document face selection on the current
document or a retained prepared candidate selected by optional `token`, and evaluates
only caller-authored limits in Rust. It does not edit geometry, unwrap, pack,
normalize texel density or publish a candidate. Mirroring, overlap and tiled charts
can be intentional; choose limits for the asset's use rather than treating those
features as universal defects. This command does not certify visual quality.
For a named selection, inspect `report.passed` before continuing. For the whole
final LOD, pass the same options as `options.uv_quality` to require acceptance during
[GLB export and saved-file verification](quality-lod-export.md).

Discover the current envelope with `describe_command` for `assess_uv_quality`, or
request `schema` for the typed bundle. Choose an ordinary session and create a
count-checked [semantic selection](agent-guide.md#select-semantically-and-check-cardinality)
first. This example selects upward faces after a revision-1 construction; inspect
the selection response and check its count against your authored expectation
before submitting the assessment. Creating the selection advances the example
to revision 2; use the revision returned by the selection command.

```jsonl
{"command":"select_normal","request_id":"top","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.999}
{"command":"assess_uv_quality","expected_revision":2,"selection":"top","options":{"channel":0,"texture_size":[1024,512],"limits":{"maximum_anisotropy":2,"minimum_texels_per_unit":64,"maximum_texels_per_unit":1024,"maximum_density_ratio":2,"maximum_overlap_pairs":0,"maximum_degenerate_triangles":0,"maximum_mirrored_triangles":0,"maximum_out_of_tile_charts":0},"hotspot_limit":16}}
```

These are example caller limits, not recommended defaults. Selections and witness
entity IDs belong to the assessed mesh. A prepared witness refers to the private
candidate identified by its token and base revision. Resolve selections again after edits and
preserve u64 IDs and revisions losslessly; Python integers are suitable.

Options require `channel` (0 or 1), `texture_size` (`[width,height]`, each integer
1..65536), and `limits` with at least one explicit limit. `hotspot_limit` defaults
to 16 and accepts 0..64. No policy limit has a default.

| Limit | Allowed values |
| --- | --- |
| `maximum_anisotropy` | finite number >= 1 |
| `minimum_texels_per_unit`, `maximum_texels_per_unit` | finite number >= 0 |
| `maximum_density_ratio` | finite number >= 1 |
| `maximum_overlap_pairs`, `maximum_degenerate_triangles`, `maximum_mirrored_triangles`, `maximum_out_of_tile_charts` | nonnegative integer counts |

Anisotropy is the ratio of singular values of the world-to-UV map, using raw UV
coordinates. It does not apply nonsquare texture pixel scaling. Texel density is
`sqrt(pixel area / world area)` using the declared texture dimensions. Degenerate
or unavailable metrics fail requested anisotropy and density-ratio checks rather
than producing a passing numeric substitute. Missing UV1 is an unsupported-input
error when channel 1 is requested.

Overlap uses f64 triangle clipping. An intersection counts only when its area is
strictly greater than `1e-10` times the smaller triangle's UV area; boundary-only
touching does not count. The bounded represented-triangle diagnostic is distinct
from a certified continuous-surface analysis. Source limits are 2048 vertices,
4096 faces and 250000 corners; the selected domain accepts at most 2048 faces and
2048 represented triangles. Overlap-count limits are capped at 2096128; other
count limits are capped at 2048. If both density bounds are supplied, the minimum
must not exceed the maximum. Requests outside supported bounds reject.

The response envelope contains `backend: "cpu-uv-quality"`, `document_id`,
`revision`, `read_only: true`, `document_changed: false`, the selection name and
`report`. Current-document responses omit `candidate_scope` and `token`.
Prepared responses identify `candidate_scope: "prepared"` and echo the requested
token. The report echoes complete options, includes authoritative `passed`,
and supplies nonempty `checks`: each check has `metric` (the limit field name),
`actual` (finite number or null), `limit` and boolean `passed`. Summary fields are `triangle_count`, `chart_count`, `overlap_pair_count`,
`degenerate_triangles`, `mirrored_triangles`, `out_of_tile_charts`, `anisotropy_max`
(nullable), `density_min`, `density_max` and `density_ratio` (nullable).
`witnesses` contains bounded entries with `metric`, nullable `face`, `triangle`,
`other_face`, `other_triangle` and `actual`; `witnesses_truncated` reports omitted
witnesses. Overlap witnesses carry the pair's UV area, while the corresponding
check counts pairs. Atlas witnesses identify a face in the out-of-bounds chart;
density-ratio witnesses are global. Truncation does not mean remaining defects are absent. A policy failure is a normal assessment response. Stale revisions,
unsupported inputs and malformed requests reject without document changes.

The standard-library Python helper is a thin transport:

```python
from mesh import assess_uv_quality

assessment = assess_uv_quality(
    client, "top",
    {"channel": 0, "texture_size": [1024, 512],
     "limits": {"maximum_anisotropy": 2, "maximum_overlap_pairs": 0},
     "hotspot_limit": 16},
    expected_revision=revision,
)
passed = assessment["report"]["passed"]
```

For an ordinary prepared edit, assess the retained candidate before explicitly
committing the same token. The selection is resolved in the prepared candidate,
so it must exist there and contain supported faces. Both the current document
revision and token's base revision must equal `expected_revision`; unknown,
discarded, consumed or stale tokens reject. Assessment leaves the document,
history and token untouched, including when the policy fails. No token is
committed or discarded by either quality helper.

```python
from uuid import uuid4
from mesh import require_uv_quality

# commands is the caller's ordinary edit batch. "top" is its named face selection.
options = {"channel": 0, "texture_size": [1024, 512],
           "limits": {"maximum_anisotropy": 2, "maximum_overlap_pairs": 0}}
with client.prepare(commands, request_id=str(uuid4())) as preview:
    assessment = require_uv_quality(
        client, "top", options,
        expected_revision=preview.result["base_revision"], token=preview.token,
    )
    preview.commit()  # Explicit publication after the authoritative policy passes.
```

`require_uv_quality` accepts the same arguments as `assess_uv_quality` and returns
the same response. On policy failure it raises `ValueError`; `error.assessment`
contains the complete copied response. The context above discards an unconsumed
preview on exit when no request is pending, including after a failed guard.
For manual lifetime management, call `preview.discard()` when rejecting a preview.
Use a fresh request ID for each new edit; replaying a prior request is recovery,
not preparation of a new historical candidate. Follow the
[transaction recovery guide](agent-guide.md#revisions-previews-and-recovery) for uncertain
commit outcomes rather than resubmitting tokens.

It validates bounded JSON, input types, revision/envelope identity, requested token and candidate scope, and report flag
consistency, but runs no geometry math or policy evaluation. Errors propagate
without retries, file I/O or resubmission. Legacy current-document responses that
omit scope and token remain supported; prepared responses must echo both. See the [review driver](../scripts/review_uv_quality.py)
and retained policy review (`artifacts/uv-quality-policy/README.md`, archived) for exact
execution and evidence scope. Transport checks run with
`python3 scripts/test_mesh_uv_quality.py`.

## Straighten a planar UV patch

`straighten_planar_uv` is an ordinary game edit, listed in
`schema.game_contracts`. Use `describe_operation` on `game` for the operation envelope. Choose a named face selection and check its
cardinality before editing, or use a count-checked program face target. It uses
a directed edge of a selected face to orient positive U. The anchor
vertex keeps its existing UV coordinate. The frame follows the selected patch's orientation.
Geometry, topology and the other UV channel remain unchanged. This edit does
not pack the chart into the unit tile.

For example, for a previously selected planar square `top` with corners
`[-1,-1,0]`, `[1,-1,0]`, `[1,1,0]`, `[-1,1,0]`, prepare this command list
with the current `expected_revision` and a fresh request ID:

```json
[{"command":"apply_to_selection","name":"top","operation":{"kind":"game","edit":{"kind":"straighten_planar_uv","channel":0,"texture_size":[1024,512],"pixels_per_unit":128,"direction_edge":[[-1,-1,0],[1,-1,0]],"anchor":[-1,-1,0]}},"output_prefix":"straightened"}]
```

Assess `top` on the returned token with `assess_uv_quality` or
`require_uv_quality`, using its `base_revision` and the same texture dimensions;
inspect authoritative `report.passed` and explicitly commit that same token only
after your authored policies pass. A failed assessment leaves the preview intact;
discard it when rejecting the candidate. Use the transaction recovery procedure
above for uncertain commit outcomes. No generated entity IDs are needed.

The density and authored coordinates are f64 inputs. Coordinate anchors must
match the exact represented source positions, without snapping or tolerance
relaxation. Dyadic coordinates such as `-1`, `0.5` and `0.125` are exact in both
f32 and f64. When choosing coordinates from `get_mesh`, its shortest f32 JSON
spelling may parse to a different f64 value: first round each coordinate back to
its represented f32, then widen that value to f64 before authoring the anchor.
For example, Python's `struct.unpack('f', struct.pack('f', value))[0]` performs
that conversion. Program Scalar controls evaluate these fields in f64.

Measured from the anchor, UV offsets are
`delta_u = physical_u * pixels_per_unit / width` and
`delta_v = physical_v * pixels_per_unit / height`. Its pixel-space map is isotropic;
the existing quality policy measures **raw UV** anisotropy. Thus the example's
1024-by-512 texture yields raw anisotropy 2, even though its pixel density is
128 texels per world unit in both directions. Choose raw-UV anisotropy limits
that reflect this declared texture aspect ratio; the operation does not change
the policy definition or loosen a failing guard.


The selected chart may include holes. The planner accepts up to 2048 faces,
2048 represented triangles and 16384 corners. It checks compatible face
orientation and planarity against the anchor plane, allowing perpendicular
distance up to `1e-6 * (1 + distance_from_anchor)` world units. Interior seam
edges, inconsistent UVs at a shared vertex, mixed winding, and degenerate UV
triangles reject. The resulting frame follows the geometry winding, including
when the source UV chart was mirrored. Output corner rounding is limited to
0.0001 pixel per component, and the relative gradient error on each triangle
must stay within 0.0001 in pixel space.

Run the [mounting plate workflow](../scripts/review_straighten_planar_uv.py) with
`python3 scripts/review_straighten_planar_uv.py` after building the release CLI.

The recorded plate comparison (`artifacts/planar-uv-straightening/comparison.json`, archived)
contains both executor reports and the save/reopen mesh comparison. Its eight cap
triangles measured 4:1 stretch before the edit and 1:1 within numerical tolerance
afterward, with 512 texels per world unit in both layouts.

## Unfold a developable UV strip

`unfold_uv_strip` is an ordinary game edit for 1–1024 consistently oriented,
convex planar quads in a developable strip or rectangular multi-row band.
`rows` is an unsigned integer, defaults to `1`, and is omitted when serializing
that default. For `rows: 1`, interior faces meet their neighbors on opposite edges.
For `rows > 1`, cutting the selected quads must yield a complete rectangle.
On an open patch, either grid dimension can supply the row count. On a closed
band, the row count measures the distance in edges between the two rims along
the cut. Discover the edit with `describe_operation` on `game` and look up its
contract in `schema.game_contracts`. Choose a named face selection and check its
count before preparing the edit, or use a count-checked program target.

The directed `start_edge` must be a selection boundary edge. It chooses the seed
face and positive U direction. `anchor` names a source vertex on that seed face
and pins its existing selected-channel UV. The planner unfolds physical hinges
at the requested pixel density. Supply exact represented source positions in
f64, using the source-coordinate conversion described above. All continuous
program Scalar fields retain f64 evaluation.

For `rows: 1`, an open strip omits
`seam_edge`, and a closed strip cycle requires `seam_edge` to name one selected
internal hinge where the chart is cut. Leave `seam_path` empty for this mode.
For `rows > 1`, omit `seam_edge`. An open band uses an empty `seam_path`. A closed
band requires one simple ordered path of exactly `rows + 1` source positions,
with consecutive positions naming selected internal edges across the rows.
`seam_path` defaults to `[]` and is omitted when empty. Its coordinates are native
f64 values. Program actions accept Scalars for each coordinate and evaluate them
in f64, just like `start_edge` and `anchor`. Existing seam flags
are preserved, and the closed cut is marked as a seam with independent corner
UVs. Since seam metadata is shared across channels, preserved flags may subdivide the
reported charts even when unfolded UV values agree at those edges. Geometry,
topology, unselected corners and other-channel UV values are preserved.

For an already selected open two-face strip `band`, whose seed face contains
boundary edge `[0,0,0]` to `[1,0,0]`, prepare this command list with the current
`expected_revision` and a fresh request ID:

```json
[{"command":"apply_to_selection","name":"band","operation":{"kind":"game","edit":{"kind":"unfold_uv_strip","channel":0,"texture_size":[1024,1024],"pixels_per_unit":128,"start_edge":[[0,0,0],[1,0,0]],"anchor":[0,0,0]}},"output_prefix":"unfolded"}]
```

Assess `band` using `assess_uv_quality` on the returned token and its
`base_revision`, with the same texture dimensions and caller-authored stretch,
density, overlap and atlas limits. Inspect authoritative `report.passed`; commit
that same token only after the policies pass, or discard the rejected candidate.
On a multi-row band, independent paths to a corner must agree within a Euclidean
distance of `0.0001` pixels before shared UVs are stored. A path conflict identifies
the two faces, the vertex and the measured discrepancy.

Use `view_preview` with the token to inspect its UV checker. A strip can exceed
the unit tile because this edit does not pack the chart. Nonsquare textures also
require raw-UV anisotropy limits reflecting their aspect ratio, as explained for
planar straightening above. Unsupported strip topology, invalid source faces,
selected overlap or unrepresentable output reject without publishing the edit.

Run the [12-sided cuff workflow](../scripts/review_unfold_uv_strip.py) with
`python3 scripts/review_unfold_uv_strip.py`. Pass `--gpu` to exercise GPU construction.

On the recorded cuff (`artifacts/uv-strip-cuff/comparison.json`, archived), the unfolded
outer band has zero overlapping triangle pairs and a maximum measured anisotropy
of 1.00000071 or less. Both copies of the cut have matching V coordinates. The
interactive cuff (`artifacts/uv-strip-cuff/cuff.html`, archived) shows an amber stripe
around the outer faces.

### Three-row cuff with two support loops

The [three-row workflow](../scripts/review_uv_band.py) uses 36 outer quads on a
12-sided hollow cuff. The loft initially marks each panel as a seam. The fixture
clears the band's internal seam flags, keeps its two perimeter rims, then prepares
`unfold_uv_strip` with `rows: 3` and a four-position `seam_path` from rim to rim.
Run `python3 scripts/review_uv_band.py` with the release CLI built. Add `--gpu`
to use wgpu recipe construction with CPU planning and validation.

The recorded comparison (`artifacts/uv-multi-row-cuff/comparison.json`, archived) shows
the outer band went from 12 charts and 396 overlapping triangle pairs to one
chart and zero overlaps. Density on its 72 triangles fell from about 6,574 to the
requested 512 texels per world unit (measured 511.9998–512.0001). The diagonal stripe crosses both support loops with less than 0.000012
pixel of phase error relative to the analytic layout. The reference and wgpu
sessions produced identical meshes and UV quality reports after native save and
reopen. The same request on a changing-slope shoulder rejected at an 8.87-pixel
path discrepancy and preserved the mesh, revision and history.
Open the textured cuff (`artifacts/uv-multi-row-cuff/cuff.html`, archived).
