# Read an ordinary section without baking its program

`inspect_section` intersects complete closed ordinary components with an authored
f64 plane. It reads either published content or one live prepared candidate and
returns world-space rings, a plane frame and a local profile. The editable source,
revision, entity IDs, history, replay receipts and preview tokens stay unchanged.
No bake or precise-session transition is needed.

Discover the JSONL command with
`{"command":"describe_command","command_name":"inspect_section"}`. It is a
read-only top-level command, not a modeling operation or program action. It adds
no native capability or checkpoint version.

## Read the live housing and its private edit

The [ordinary program](examples/inspect-section/program.json) builds an attributed
through-port housing: 34 vertices, 37 faces and 68 physical triangles. It retains
31 declared quad diagonals, varying world-XY UV1 plus constant RGBA on every face. Its
`height` parameter stays editable. This is the untrimmed source of the
[plane-trim example](plane-trim.md); the section query does not clip it.

Apply the [JSONL example](examples/inspect-section/example.jsonl) in a fresh
ordinary session, or use the SDK:

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/inspect-section/program.json").read_text())
target = {"source": {"kind": "output", "step": "housing", "role": "faces"},
          "entity_kind": "face", "min_count": 37, "max_count": 37}
plane = {"origin": [0, 0, 1], "normal": [-0.125, -0.0625, 1]}
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="housing")
    section = client.inspect_section(target, plane, expected_revision=client.revision)
    with client.prepare([{"command": "set_parameters", "values": {"height": 2.5}}],
                        request_id="taller", detail="compact") as pending:
        candidate = pending.inspect_section(target, plane)
        assert candidate["entity_scope"] == "unpublished_candidate"
        assert candidate["token"] == pending.token
        # Further queries and the original commit/discard remain available.
        pending.commit()
```

The raw request requires `expected_revision`, a count-checked face `target` and
`plane: {origin: [f64;3], normal: [f64;3]}`. Optional `token` selects the exact
private candidate; omitting it (or passing null) selects published content.
The current ordinary revision must match first. A token must then belong to this
live session and have that current base revision. Unknown, discarded, consumed,
foreign-session or stale tokens reject. A current revision supplied alongside an
old candidate does not make that candidate current. Resolve targets only against
the chosen source: candidate-only named outputs need not exist in the base.

The complete result has `document_id`, `revision`, `entity_scope`, `token`,
`read_only: true`, `document_changed: false` and `report`. Published scope is
`"published"` with `token: null`; private scope is `"unpublished_candidate"` with
the exact token and guarded base revision. `report` contains:

- `frame`: authored plane origin and a deterministic plane-only orthonormal
  `x`, `y`, `normal` basis.
- `regions`: each world-space f64 `outer` ring and its `holes`, a local `profile`,
  and contributing `source_faces` IDs scoped to this content.

Keep u64 IDs lossless. Private ancestry IDs are observations of a candidate,
not published references. Agent-facing requests should use semantic targets.

For a spacer that must follow future source or plane edits in the same program,
use [associative section extrusion](extrude-section.md). `extrude_section` retains
the selected source and derives a detached capped solid directly from its world
section. The read below remains useful when a caller wants a standalone profile.

## Build a separate gasket from the returned geometry

For the fixture's plane `z = 1 + x/8 + y/16`, the section has five outer corners
and one four-corner bore after exact-collinear simplification. Its physical area
is `(59/8)*sqrt(1 + 1/64 + 1/256)`. Reconstruct a world point from a profile point
`[u,v]` as `frame.origin + u*frame.x + v*frame.y`.

The returned `profile` is a geometry-only source: material 0, Flat shading,
without inherited source UV1 or colors. To author an ordinary gasket in a new
session, convert the profile's loops to ordinary polygon shapes:

```python
profile = section["report"]["regions"][0]["profile"]
gasket_program = {"version": 1, "parameters": {
    "thickness": {"value": 0.09375, "min": 0.0625, "max": 0.125}}, "steps": [
    {"name": "gasket", "action": {"kind": "profile",
        "outer": {"kind": "polygon", "points": profile["outer"]},
        "holes": [{"name": h["name"], "shape": {"kind": "polygon", "points": h["points"]}}
                  for h in profile["holes"]]}},
    {"name": "thicken", "action": {"kind": "edit",
        "target": {"source": {"kind": "output", "step": "gasket", "role": "faces"},
                   "entity_kind": "face", "min_count": 1, "max_count": 1},
        "operation": {"kind": "extrude_profile", "height": {"parameter": "thickness"}}}}
]}
```

This gasket starts in the local XY frame; place it using the returned frame if
world placement is needed. Normal ordinary profile/constructor limits and
publication precision guards still apply. A section report does not promise
that every exact f64 ring can be published as binary32 ordinary geometry.

## Supported geometry and bounds

The whole source must pass ordinary validation and be an oriented manifold with
connected vertex fans. Only selected components require simple triangle/quad
faces; unrelated ordinary ngons and named face holes are allowed, and unselected
components may be open. Whole-source bounds are 4,096 faces, 16,384 vertices,
32,768 edges and 8,192 actual physical triangles, including holes. The target must declare
`1 <= min_count <= max_count <= 2048` and resolve complete closed components
with at most 2,048 physical triangles. Every selected component must genuinely
cross the plane, and no selected source vertex may lie exactly on it. A missed
component, partial/open selection, coplanar facet or ambiguous section rejects.
Asset and precise sessions require their own explicit interfaces; this command
reads ordinary sessions only.

Plane coordinates stay authored f64; finite nonzero normals are required. The
solver uses actual ordinary physical triangles, including the current diagonal
of an undeclared quad. It assembles exact rational sections and removes only
exactly collinear stations, with existing 4,096-bit arithmetic, four-million-work,
8,192-polygon and 32,768-input-corner bounds. Each simplified rim has 3–64 corners;
each region has at most 64 total outer and hole corners. World f64 conversion and
profile/frame roundtrip have source-feature-relative 1e-12 guards. There is no
rounding allowance, tolerance-based merge, resampling, geometry publication or
source field transfer in this read. Unselected polygons never contribute section
ancestry or frame construction and remain byte-identical. The mixed-domain
working source contains only selected components; its section conversion/frame
guards use that selected source feature. Previously supported whole triangle/quad
sources retain the original solver route and guard scope. See the
[mixed housing and holed gland](plane-trim-mixed.md) for source-preserving reads
and a selected trim in the same ordinary program.

Run `python3 scripts/review_inspect_section.py --mode both --out NEW_DIRECTORY`
to query the actual published/private program, compare independent world rings,
plane-frame reconstruction and area, preserve checkpoint bytes including replay
receipts, and build an editable closed annular gasket with expected volume
`section_area * thickness`. The driver records each executor and requires an
actual adapter for GPU mode; the section solver itself runs on the CPU. Retain
its report for verification claims. This guide alone claims no new runtime result.
