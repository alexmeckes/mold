# Drafted, stepped and hollow profile solids

Three operations turn one isolated concave profile with named holes into a closed
solid. Discover exact direct, selection and program inputs with
`describe_operation`. Existing `extrude_profile`, `hollow_extrude` and `loft`
contracts remain unchanged. Optimization is paused.

| Operation | Controls | Construction |
| --- | --- | --- |
| `profile_extrude_draft` | `height`, `top_offset` | Two sections: source at height zero, signed miter offset at the requested height |
| `profile_extrude_stepped` | `stations: [{height, offset}, …]` | Connect matching source corners through an explicit sequence of sections |
| `profile_hollow` | `stations`, `wall`, `floor` | Outer sections plus an inset cavity, cavity floor and rim; floor zero makes a through sleeve |

All controls are authored f64 values, including program Scalar expressions. They
are not rounded to f32 before target construction. Positive offset expands the
material region: the outer boundary grows and holes shrink. Negative offset does
the reverse. Offsets are physical distances from the original supporting edge
lines, rather than scaling about a center. The draft control specifies total
top offset; for a straight side its signed draft angle is atan(top_offset/height).

## Stations and hollow construction

Stations include the initial `{height:0, offset:0}`. Use 2–16 stations,
nondecreasing heights and distinct consecutive height/offset pairs. The first
interval must have positive height. Later equal-height sections with different
offsets create horizontal shoulders; repeated identical sections reject.
Corresponding edges form logical quads with explicit diagonals. Caps retain
logical named holes.

For a hollow body, each cavity section uses `outer_offset - wall`.
Wall distance is measured in the horizontal profile plane; it is not a promise
of constant perpendicular thickness on sloping walls. The source holes remain
through holes. A positive floor closes the cavity while retaining those holes.
Its offset is interpolated in authored f64 arithmetic within the first height
interval. Require `0 <= floor < first_positive_station_height`.
The top rim connects the corresponding outer and cavity boundaries.
A horizontal hollow shoulder must be narrower than the wall; overlapping
shoulders and surface contact reject. With floor zero, each source boundary
produces its own closed sleeve component; a holed source therefore produces
separate outer and hole sleeves. A positive floor connects those walls.

Example program edit, with a separately supplied exactly-one-face target:

```json
{"kind":"profile_hollow","params":{"wall":0.5,"floor":0.5,"stations":[{"height":0,"offset":0},{"height":3,"offset":0.375},{"height":3,"offset":0.625},{"height":3.5,"offset":0.625}]}}
```

## Supported geometry and precision

The source must be an isolated ordinary CCW face in XY at z=0, with CW holes,
at most 64 total corners and at most 16 holes. Concave and nonorthogonal outlines
are supported when all sections preserve ring correspondence and topology.
Collinear/near-parallel corners, miter ratios above 1000, reversed edges,
collapsing holes, changed nesting and crossings reject. These operations do not
repair topology or remove a disappearing boundary.

Authored heights and absolute offsets are at most 1e6. Wall must be finite,
positive and at most 1e6. All dimensions and source geometry must be finite.
The original f64 targets are audited before f32 construction. Conversion error
is bounded by 2e-6 times the smallest audited feature: source/section edges,
nonadjacent boundary gaps, nonzero offset/height intervals, wall and floor spacing,
cavity clearance and generated side-triangle altitudes. Coordinates must stay
within 1e8 times that scale. Existing cap triangulation and whole-mesh topology,
fold and exact represented-coordinate intersection validation also apply.
Unsupported precision rejects rather than changing a station or relaxing a guard.

## Fields, identity and output roles

The selected source face and vertices are consumed. Unrelated components retain
their geometry, IDs, fields and edge metadata exactly. Each generated face records
the source face as ancestry and inherits its material and shading.

Generated caps use XY UV0. Walls, rims and shoulders use unit quad charts.
UV1, when present on the source, receives the generated UV0 chart.
Arbitrary authored UV layouts are not preserved. Nonuniform per-corner RGBA
is supported: corresponding station corners copy their original source samples,
including independent ring reversal on bottom caps. No colors are invented when
the source lacks the channel. Generated edges are seams with zero crease;
protected source creases reject.

Face roles include `faces`, `top`, `bottom`, `outer_walls`, `hole_walls`,
`hole_walls.NAME`, `inner_walls`, `rim`, `floor`, and `station_N`.
Inapplicable standard aggregates are empty. Hollow bodies have a rim instead of
a top cap; sleeves have a bottom rim instead of a cavity floor.
Resolve outputs again after regeneration and count-check selections.
Named roles do not make retired numeric IDs reusable.

Native recovery requires `profile_solid_construction_v1` wherever the new
operations occur in current content, history or request receipts, including
abandoned branches. Older checkpoints with no new-operation use upgrade normally.
Direct Rust operations, named selections, editable programs and JSONL use the
same planners and guards.

## Verification workflow

The [frozen enclosure examples](examples/profile-solid-construction/README.md)
exercise a concave through-slot housing with drafted walls, a stepped lid seat,
authored fields and parameter regeneration. Independent expected coordinates,
section-area integrals, closed topology and recovery are compared on CPU and Metal.

```sh
python3 scripts/verify_profile_solid_construction.py --mode both \
  --out artifacts/local/my-profile-solids
```

Topology, section offsets and precision audits run on the CPU. The configured GPU
executor constructs the planned mesh, followed by CPU publication validation.
This milestone makes no performance or GPU-scaling claim.


## Retained acceptance

The root report (`artifacts/profile-solid-construction/verification.md`, archived) records
three frozen cases passing every gate on CPU and Apple M5 Pro/Metal. The additional
combined-control enclosure completes recovery with exact CPU/GPU meshes and GLB,
but misses its frozen volume gate: error 4.14335e-6 versus 2e-6 allowed. Every vertex
is the nearest f32 representation of the independent original target. This is a
retained fidelity failure; no inputs or tolerances were relaxed. Acceptance remains
partial. Focused verification passes 136 distinct Rust and 179 Python tests.

The separate [precise profile-solid path](precise-profile-solids.md) now accepts
the original combined edit with its unchanged canonical position/volume gates.
Its retained verification (`artifacts/precise-profile-solids/README.md`, archived) uses
authored f64 profiles and precise feature stacks. This is a separate API path;
the ordinary f32 result and historical failure above remain unchanged.
