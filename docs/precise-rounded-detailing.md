# Precise rounded solid detailing

Optimization is paused. The opt-in precise path adds sampled circular profiles
and segmented fillets to the bounded planar solid-detail workflow. These are
authored f64 precise features, separate from ordinary Scalar program actions.
Read [solid detailing](precise-solid-detailing.md) for source disks, attributes,
precision limits and the immutable-source feature stack.

Enter with `precise_begin`, then discover `precise_rounded_solid_detail` and
`precise_rim_fillet` using `describe_operation`. Discover `precise_apply` or
`precise_prepare` with `describe_command`; `schema` includes the typed stack
definitions and edits. A feature uses `operation: "rounded_solid_detail"` with
an explicit count-checked face `target`, `profile`, `params` and a separate
`exit` target for through openings. It requires the same closed solid and
planar connected source disk as the sharp detail operation.
The [small editable example](examples/precise-rounded-detailing.jsonl) includes
discovery, a rounded pocket and blended boss, a batch radius/segment edit and
feature inspection:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-rounded-detailing.jsonl
```

The profile contains exactly four world-space rectangular `points`, a positive
`corner_radius` at most half the shorter authored side, and
`corner_segments` from 2 through 16 per quarter circle. The four original corner
coordinates remain authored controls; radius rounds their inward corners.
Equality with half a side produces a capsule; equality with both sides produces
a sampled circle. Tangent duplicates are removed only at exact authored
equality. Use actual f64 edge arithmetic: decimal endpoints `3.1` and `3.25`
have represented separation `0.1499999999999999`, whose half is
`0.07499999999999996`. A nominal radius `0.075` exceeds that bound and rejects.
No snapping or tolerance widening establishes a capsule.

Parameters have these complete forms:

```json
{"kind":"pocket","depth":0.75,"rim_radius":0.1,"base_radius":0.075,"segments":4}
{"kind":"through","rim_radius":0.1,"segments":4}
{"kind":"pad","height":0.75,"rim_radius":0.1,"base_radius":0.075,"segments":4}
```

`segments` is 2 through 16 per quarter-circle normal section. Fillet radii are
nonnegative and at most `1e6`; the positive profile corner radius is also bounded
by `1e6`. The rim/base sum must be strictly less than depth/height. Zero omits
that band. An inward offset must leave a strictly positive profile corner
radius; the source and exit boundaries, remaining material, topology and
resource guards still apply. Pocket mouths expand outward by `rim_radius`;
their straight walls follow the authored rounded footprint. A pocket-floor
fillet turns inward by `base_radius`. A pad-base fillet expands its attachment
outward by `base_radius`; a pad-top fillet turns inward by `rim_radius`.
Through openings have a rounded entry and sharp exit. Validation first checks
the enclosing unrounded rectangle and its sharp detail against the existing
solid-detail contract. That conservative footprint and sharp result must fit;
clearance of the rounded boundary alone does not establish support.

Each corner band follows fixed planar circle centers and sampled radii, and
welds to the adjacent straight bands. These supported corner patches form part
of the same watertight solid. They are sampled concentric patches, with no
general rolling-ball construction or analytic smooth-surface claim. Face roles
are `faces`, `surface`, `exit_surface`, `walls`, `floor`, `top`, `fillet`,
`rim_fillet`, `base_fillet` and `corner_patch`. The aggregate fillet role overlaps
its rim/base subsets and corner patches; do not treat these as disjoint face
partitions. Opening and terminal vertex/edge loop roles follow the existing
detail naming. Discover and count-check the actual regenerated outputs.

A standalone `operation: "rim_fillet"` has complete
`params: {"radius":0.0625,"segments":2,"boundary":"outer"}`. It supports the
same planar disk/annulus with straight adjacent side quads as `rim_chamfer`.
Its straight-edge normal sections are circular. At sharp polygon corners,
shared miter junctions weld neighboring strips; these junctions are not
spherical patches, and its `corner_patch` role is empty. It publishes
`faces`, `surface`, `walls`, `fillet`, `rim_fillet` and lower/upper vertex/edge
loops. Apply it before details that remesh its adjacent side quads.

`edit_rounded_solid_detail` takes the feature `name`, complete `params` and an
optional complete `profile`. `edit_rim_fillet` takes `name` and complete
`params`. Rounded details keep their four-corner count, operation kind and
target/exit domains; a standalone rim keeps its source target and boundary mode.
Radii, dimensions, placement and segment
counts of detail features can change; a downstream count or geometry failure
rejects the whole regeneration. Detail profile edits do not change the immutable
source constructor boundaries. Use `edit_batch` for coupled source/detail/rim
edits. Inspect retained definitions with revision-guarded `precise_inspect_features`.
Native recovery requires `precise_rounded_solid_detailing_v1`, including retained
history and undo branches, and uses the unchanged 64 MiB checkpoint limit.

The [workflow driver](../scripts/verify_precise_rounded_detailing.py) extends the
same original [enclosure fixture](examples/profile-solid-construction/manifest.json)
and unchanged source wall/height/draft cycle. It retains its connector opening,
recessed label and two separately bound original floor-triangle boss domains,
adding a capsule connector, rounded recess, blended bosses and segmented outer
lip. Corner and band sample counts change from two to three and return to two;
all new parameters are recorded explicitly for each stage. Source-only previews
independently check both original target domains before defining the full stack.
Separate pocket, through-opening and pad fixtures use a simple rectangular solid.

```sh
python3 scripts/verify_precise_rounded_detailing.py --mode both --out artifacts/local/my-precise-rounded-details
PYTHONPATH=scripts python3 -m unittest scripts/test_precise_rounded_detailing.py
```

The independent oracle constructs circle samples from authored dimensions and
integrates the represented cross-section areas between those samples. Matching
edges of consecutive rings are parallel, making their connecting quads planar;
the quadratic area integral is exact for this bounded template. It is calibrated
against separately closed triangle-fan/strip meshes. The gate measures the
sampled solid volume, rather than substituting ideal smooth circle volume.
It preserves the original `2e-6` position/volume gates, checks closed oriented
edge incidence, vertex fans, Euler characteristic, fields, named roles and
actual GLB triangle winding. Export volume is a diagnostic under the separate
unchanged f32 position gate.

Recovery checks cover private previews/discard, successful changed-state
prepare/commit, request replay, rejected-edit
atomicity, changed-state native reopening, undo/redo, continued regeneration and
byte-identical returned-state reopening. Only baseline/changed/returned native
states are retained; temporary recovery saves are removed after checking.
Compact protocols retain full requests and hashes of every response. Source,
binary and original fixture hashes bind each run. A retained source overlay
contains the tracked Git patch and copies of untracked source files needed to
reproduce the tested checkout; it contains no binary copy. Exact CPU/actual-GPU agreement
is a separate gate from independent geometry; an unexecuted driver establishes
no acceptance or performance claim.

The retained paired acceptance (`artifacts/precise-rounded-detailing/README.md`, archived)
passes all four cases and 24 stages on explicit CPU reference and actual Apple M5
Pro / Metal, with exact mesh/field/role/source/GLB/request agreement and verified
source, executable and original fixture hashes. Worst canonical volume error is
5.684341886080801e-13, and decoded GLB position error is 3.747381942531547e-7
under the unchanged 2e-6 gates. Largest checkpoint size is 54,324,815 bytes;
returned states reopen and save byte-identically. Exported volume remains a
separate diagnostic. Sixteen focused Rust tests, 374 Python tests, strict Clippy,
ten exact old checkpoints and the nine-request example pass. The complete workspace
run passes 2,344 tests across 452 groups, with six existing manual diagnostics
ignored and successful doc-test groups for six crates. Static decoded-GLB full views and fixed-scale closeups
were reviewed; browser/material/UV appearance acceptance remains unexecuted.
