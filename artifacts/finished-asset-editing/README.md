# Robot forearm acceptance workflow

Run from repository root:

```sh
python3 artifacts/finished-asset-editing/build-fixtures.py
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/finished-asset-editing/verify.py --out artifacts/finished-asset-editing/verified/<fresh-attempt>
/tmp/geometry-schema-venv/bin/python artifacts/finished-asset-editing/verify-schema.py \
  --out artifacts/finished-asset-editing/verified/<fresh-schema> \
  --requests artifacts/finished-asset-editing/verified/<fresh-attempt>/requests.json \
  --requests artifacts/finished-asset-editing/verified/<fresh-attempt>/reference-requests.json
```

The generator writes a parameterized twisted cover with two curved support cuts,
a rail slide, recessed access panel and a thick rounded-rim shell. Four concave
longitudinal corners of a separately authored cuff opening receive prismatic
bevels. Six attributed fasteners project to the cover using actual triangle
normals and a requested 0.008-unit clearance from their underside anchors. The
cuff is reused twice in the assembly. Width changes from 2.4 to 2.5 and recess
depth from 0.025 to 0.03; sampling origins track width and contacts reproject.

The verifier compares actual GPU/reference results at the existing 2e-6 position
and UV tolerance, with other fields exact. It checks closed parts, represented
intersections, both sets of mounting contacts against independently reconstructed
triangles, full source corner-channel preservation across copies, bore rays,
atomic rejection, undo/redo and native reopening with continued editing.

Curved cuts deliberately reprofile triangle interiors. The recessed panel uses a complete central quad region; an intermediate
snapshot independently proves support editing on 48 explicit quads. Final cuff UV1 is authored after beveling, avoiding an
unsupported multi-parent varying chart. UVs are authored for channel preservation;
this fixture does not claim a nonoverlapping atlas or uniform texel density.

Mounting checks certify the selected anchors and rigid footprints relative to
hit planes, with whole authoring-mesh intersections separately rejected. They do
not certify continuous footprint conformance to a mathematical smooth surface.
Assembled parts may overlap intentionally and are not Boolean-unioned.

See [verification results](verification.md) and the [API guide](../../docs/finished-asset-editing.md).
