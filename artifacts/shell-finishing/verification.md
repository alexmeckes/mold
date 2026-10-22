# Shell finishing verification

Optimization remained paused. Three Sol 6.1 agents implemented the modeling and
API changes; the orchestrator reviewed source compatibility, integration and the
actual exported asset. Review preserved legacy solidify geometry/IDs/UV0 while
adding attribute transfer, and corrected floating fasteners in the acceptance fixture.

## Source checks

The full release workspace suite passed **460 tests, 0 failed**, with one existing
ignored manual diagnostic. Strict workspace Clippy and rustfmt also pass.
[Source-check results and logs](verified/source-checks/report.json) and
[source hashes](verified/source-checks/source-hashes.json) record the checked tree.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
python3 artifacts/shell-finishing/build-fixtures.py
python3 artifacts/shell-finishing/verify.py --out artifacts/shell-finishing/verified/<fresh-run>
/tmp/geometry-schema-venv/bin/python artifacts/shell-finishing/verify-schema.py \
  --out artifacts/shell-finishing/verified/<fresh-schema-run> \
  --requests artifacts/shell-finishing/verified/attempt02/requests.json \
  --requests artifacts/shell-finishing/verified/attempt02/reference-requests.json \
  --requests artifacts/shell-finishing/verified/legacy-unholed-reopen/requests.json
```

The LTO override applies only to this verification invocation; Cargo profiles were
not changed. It avoids the host's problematic thin-LTO compilation path. GPU tests
use the actual Apple M5 Pro / Metal adapter, with no silent reference fallback.

## Shoulder workflow

The [recorded workflow](verified/attempt02/report.json) contains 802 source vertices,
941 logical faces and 4 exported meshes totaling 1,576 triangles. The body has inward
thickness 0.02 with 0.005-wide, three-segment rounded outer and vent rims. The tube
has a named rectangular bore, and seven closed fastener heads follow sampled facet
arclength. Width changes from 3.2 to 3.3 and panel depth from 0.020 to 0.022.

GPU and reference use the same policy: position, UV0 and UV1 differences must stay
within 2e-6, with all remaining mesh fields exact. The maximum recorded position difference is 4.76837158203125e-7; UV0 and UV1
match exactly.
Original body face fields and UV0/UV1/colors survive shell finishing exactly.
All resulting faces have authored UV1 and colors. Closed-edge counts, represented
self-intersections, the two open vent rays, thickness rays, failed-edit atomicity,
undo/redo and native reopening/continued replay are checked.

The center thickness ray measures 0.0200000169. The annular tube cap material ray
hits at distance 0.050000032, while the bore-center ray travels to 0.086620720
before hitting an inner wall. This proves an actual opening at the sampled cap.
[Cap contact checks](verified/attempt02/cap-attachment-proof.json) examine 20 outer
and bore cap vertices at each width, with maximum distance error 8.433e-8.
[Default](verified/attempt02/attachment-default.json) and
[resized](verified/attempt02/attachment-resized.json) head checks use represented
shell triangles and confirm that each head straddles its local supporting surface.
These are bounded, sampled checks, not global or continuous contact certification.

Parts are disjoint in document authoring space and placed by assembly frames.
Fasteners intentionally penetrate the shell at their seats. The assembly is not a
Boolean union. UV0 is authored and routed/repeated parts use planar UV1; no
nonoverlapping atlas, uniform density or constant continuous wall-thickness claim
is made. The initial partial attempt01 was stopped after review identified floating
heads; attempt02 uses the corrected seating geometry.

## Export and visual review

[Khronos glTF validation](verified/attempt02/shoulder.glb.validation.json) reports
zero errors and warnings, with 22 informational notices about unused texture
coordinates/tangents and identity node matrices. [Actual Godot import](verified/godot-shoulder/report.json)
checks 4 mesh instances and all 1,576 triangles, transformed bounds, material names,
full finite UV0/UV1/color channels and valid normal/tangent frames, with no failures.
The [independent binary audit](verified/attempt02/independent-export-audit.json)
confirms all 4,728 exported position/UV0/UV1/color corner tuples exactly match the
authored source after f32 packing, all six PBR materials match their options within
1e-6, and both UV channels have no collapsed exported triangles. This does not
assert a nonoverlapping UV atlas or exact round-tripped Godot channel values.

The orchestrator inspected [isometric](verified/attempt02/isometric.png),
[top](verified/attempt02/top.png) and [front](verified/attempt02/front.png) views of
the actual GLB buffers. The [viewer](verified/attempt02/shoulder-viewer.html) uses
color-coded material groups for geometry inspection; it is not a PBR beauty render.
The final export identity is checked against the asset imported into Godot and
reviewed in the browser.

## API and compatibility

The [schema audit](verified/schema-final/report.json) checks 18 schemas, 52 operation
contracts, 36 game contracts, 53 JSONL requests and all three guide examples.
The [final binary identity check](verified/final-binary-identity/report.json) repeats
fresh GPU and reference construction: each complete mesh exactly matches its
accepted baseline, and the exported GLB is byte-identical.
The [legacy reopening check](verified/legacy-unholed-reopen/report.json) confirms
that the prior unholed multi-span shoulder checkpoint still loads through the final
CLI. Empty hole arrays are omitted from serialization to preserve old checksums.
New shell/curve payloads and hollow sweeps require `shell_finishing_v1`; migration
checks inspect current content, history and recorded requests. Existing solidify
retains its prior geometry and accepts optional corner attributes as an extension.
