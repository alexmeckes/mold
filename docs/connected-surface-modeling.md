# Connected surface modeling

Quad sheet output, variable open sections and welded open-chain lofts extend
[rail-guided surfaces](rail-guided-surfaces.md). These are bounded polygon tools;
optimization remains paused. Discover each request with `describe_operation` or
`schema`: direct operations, named-selection wrappers and program edits have
separate shapes.

## Quad sheet output

`two_rail_sweep` and `open_section_sweep`, together with their `_resources`
program actions, accept `topology: "quads"`. Each grid cell becomes one quad with
explicit `zero_two` triangulation. Authored fold, represented topology, contact,
precision and resource guards remain in force. Quad output supports downstream
polygon editing; it does not promise planar cells, smoothness or shell feasibility.

Omitting `topology` retains the existing two-triangle cell allocation. These
legacy forms omit the default triangle value when serialized, preserving old
checkpoint normalization. Existing triangle requests retain their earlier native
capability requirements. Quad mode additionally requires
`connected_surface_modeling_v1`.

Both representations generate normalized grid-index UV0 and the requested
material, preserving unrelated source geometry, IDs and attributes. Face roles
remain `faces` and `surface`; edge and vertex roles remain `left`, `right`,
`start` and `end`. Use these roles with count-checked targets, resolving again
after regeneration. The existing two-rail width-fraction and open-sweep physical
section conventions remain unchanged.

## Variable open sections

The direct `variable_open_sweep` takes `params.path`, `initial_up`, `stations`,
`topology` and `material`. The path contains 2–513 f64 points. Each of 2–32
stations contains a physical chord `distance`, `rotation_degrees` and an explicit
open `section` of 2–64 `[x,y]` points. Every section has the same point count;
indices provide authored correspondence. Distances strictly increase within the
path length and need not include its endpoints. Rotations are finite and bounded
to +/-3600 degrees. Sections must be simple open chains with no repeated closing
endpoint; there is no automatic correspondence or resampling.

Projected `initial_up` defines local Y on the first path segment. Local X is
Y crossed with the tangent; positive rotation turns X toward Y. Minimal rotations
transport the frame along the path. An exact interior knot uses its outgoing
segment frame; the final endpoint uses its incoming frame. Parallel up vectors,
collapsed directions and reversing frames reject. This differs from the averaged
interior ring frames of `open_section_sweep` and the incoming-knot tangent reported
by path inspection.

Only declared stations create rows. Each row uses that station's section and
rotation; explicit triangle or quad cells connect corresponding world-space
corners of consecutive rows. There are no additional rows at intervening path
knots and no interpolation of local sections or rotation controls. Thus a sparse
station list can cut across a curved path. Author enough stations for the desired
represented sheet and inspect the result. Output remains uncapped and open, with
the same face and boundary roles as other sheet constructors.

`variable_open_sweep_resources` is a program action. Its `path` names an earlier
sampled path; each station's `section` names an earlier `define_open_section`.
Distances, rotations, up and section points support f64 Scalar controls. References
resolve only within the same program or isolated body scope. Missing, forward,
wrong-kind and outer-body references reject atomically. Definitions validate even
when unused. `inspect_program_open_section` reads the authored f64 points without
publication; inspection is a CPU diagnostic.

## Welded open-chain lofts

The direct `attached_chain_loft` takes `first` and `second` edge lists and
`params`. Each selection is one connected, unbranched open boundary chain of
1–64 distinct edges with one incident face per edge. Chains have equal edge
counts and share no vertices. The first chain follows its owner face winding;
the second reverses owner winding. Input list order does not choose traversal.
There are no geometric anchors, automatic endpoint matching or closed-loop mode.

`params.sections` contains 0–16 interior world-space guide sections. Each has
exactly edge count plus one f64 `points`, in the established chain order.
`segments_per_span` is 1–32. Each span linearly interpolates between the two
neighboring endpoint or guide sections; it does not use the curved interpolation
of the separate closed-loop `attached_loft` operation. Both source chains reuse
their exact vertex IDs and positions. Interior rows generate explicit-diagonal
quads. Folded, collapsed, intersecting and poorly represented cells reject.

The named-selection wrapper takes the first selection as the command's `name`
and the other as `operation.second`. A program `edit` uses its primary edge
`target` and a separate count-checked edge target in `operation.second`; both
require 1–64 edges and re-resolve on regeneration. Guide coordinates remain f64
through Scalar evaluation. Consume face roles `faces` and `side_faces`; edge
roles `first`, `second`, `start`, `end`; and vertex roles `first`, `second`,
`start`, `end`, `inserted`, `ring_N` and `guide_N`. Numbered interior rows use
one-based `ring_N`; guides use zero-based `guide_N`.

Source faces and corner fields remain unchanged. Generated faces use each first
chain edge owner's material and shading, with unit quad UV0 charts. Corresponding
owners must agree on presence of UV1 and colors; generated UV1 uses unit charts,
and colors interpolate between corresponding source endpoint colors over the
whole loft. Retained edges preserve their fields. New edges are seams;
interior cross-section crease values use the maximum of the corresponding source
boundary creases,
while longitudinal new edges have zero crease.

## Precision, bounds and recovery

Paths, frames, distances, rotations and guide construction retain authored f64
arithmetic. Sheet sections validate both authored and independently f32-lowered
chains; nonzero section-coordinate underflow rejects. Paths and up directions
are evaluated in f64 rather than independently cast to f32. Generated world
positions undergo the ordinary f32 placement audit, including nonzero underflow,
range at most 1e8 times the smallest neighboring grid spacing and error at most
2e-6 times that spacing. Do not pre-round resources or loosen these guards.

Sheets bound total vertices and faces to 100000 each, derived triangles to
1000000 and ID allocation to available u64 capacity. Chain lofts additionally
bound source faces to 4096, source vertices to 16384, source edges to 32768,
result faces to 16384 and result vertices to 65536. Their placement audit also
accounts for final rail spacings and triangle altitudes, retaining original guide
operands and exact endpoint constraints. Whole candidate topology, attributes
and geometric contacts validate before publication.

CPU code plans geometry and topology; the configured executor constructs the
recipes, followed by publication validation. There is no silent CPU fallback.
Variable open sweeps and attached chain lofts require
`connected_surface_modeling_v1` for native recovery. Atomic parameter updates,
revision guards, previews, replay, undo/redo and full/current-state checkpoints
retain their existing contracts. References are revision scoped; clients must
preserve u64 IDs losslessly.

## Connected canopy fixture and verification status

The [editable program](examples/connected-surfaces/program.json) and
[recipe builder](../scripts/connected_surface_canopy.py) compose a quad roof,
existing lip sheet, welded fascia, shell operation and variable-section gutter,
beside an unrelated component. Parts are staged apart for independent inspection
and assembly placement. The fixture exercises named outputs and editable controls;
it does not establish structural behavior, roof drainage or collision clearance.

The [driver](../scripts/verify_connected_surfaces.py) is intended to check baseline
and changed controls using independent f64 vertex, area, volume, thickness and
topology expectations; attachment endpoint reuse; atomic rejection and document
recovery; native checkpoints; exports; and explicit CPU versus actual GPU
agreement. Its engine-free [calibration tests](../scripts/test_connected_surfaces.py)
include negative controls. Use a fresh ignored directory:

```sh
python3 scripts/verify_connected_surfaces.py --mode both --out artifacts/local/my-connected-canopy
```

**Acceptance is partial.** The three bounded primitives are implemented. The
retained verification (`artifacts/connected-surface-modeling/README.md`, archived) separates
the primitive workflow (`artifacts/connected-surface-modeling/primitive-workflow/summary.json`, archived)
from the failed finished canopy. The primitive-only workflow passes baseline and
changed controls on explicit CPU reference and actual Apple M5 Pro / Metal with
exact meshes, IDs, assemblies and GLB bytes. It omits only the shell step: the
roof/fascia/lip remain welded in the source mesh, while assembly face groups are
split for viewing. Independent vertex, area and topology checks and transactional/
native recovery apply to that unshelled scope. This is not finished-shell or
thickness acceptance.

The later [precise surface solids workflow](precise-surface-solids.md) clears the
original canopy's geometry and export gates through explicit precise shelling and
placement. The ordinary-f32 workflow documented here still rejects under its
unchanged guards; its historical partial result is preserved.

Run the narrower acceptance driver independently:

```sh
python3 scripts/verify_connected_surface_primitives.py --mode both --out artifacts/local/my-connected-primitives
```

The original finished canopy rejects at `quad_shell` **before staging** on both
actual executors: CPU report (`artifacts/connected-surface-modeling/connected-surfaces-reference-2/summary.json`, archived)
and Metal report (`artifacts/connected-surface-modeling/connected-surfaces-gpu-2/summary.json`, archived).
Baseline thickness 0.1 produces target
`[2.4175721600259523, 4.44551924711307, 0.1364017636888172]` at local feature
`0.10000000149011612`. Its nearest-f32 Y error is `2.0021359059541055e-7`, above
the unchanged `2.0000000298023224e-7` placement bound. Changed thickness 0.12
produces target `[3.345146333812958, 5.826792105226851, -0.5438626352555691]`
at local feature `0.05778997265372155`; nearest-f32 Y error
`1.3491597083969964e-7` exceeds `1.155799453074431e-7`. No target, fixture
thickness or guard was changed to turn either rejection into a pass.

A synthetic changed staged shell separately reaches about 9.92e-7 thickness error
against the fixed 8e-7 oracle bound. That is hypothetical downstream behavior:
the actual constructor already rejects before staging. Likewise, a separate
U-section thickness-0.1 control rejects while a distinct 0.25 control passes;
that positive control does not clear the original canopy rejection.

The final primitive run verifies all 967 frozen source hashes and its executable
hash in the post-run audit (`artifacts/connected-surface-modeling/primitive-workflow/post-run-hash-audit.json`, archived).
Maximum coordinate error is `1.0656095845718028e-6` under `2e-5`; maximum area
error is `1.7209692042552405e-6` under `2e-4`; unrelated closed-component volume
error is `7.152557407463789e-9` under `2e-5`. These measurements apply to the
unshelled primitive workflow. The legacy compatibility proof (`artifacts/connected-surface-modeling/checks/legacy/report.json`, archived)
loads the old baseline and changed checkpoints exactly and regenerates their
triangle meshes, IDs and attributes exactly through the new constructors.

Final focused validation passes **191 Rust tests**: 17 model (6 chain, 5 variable
sweep, 6 rail), 13 document, 136 native, 21 CLI, one schema-contract test, one
program preallocation-bound test and two GPU-crate tests. The latter use explicit
CPU reference and actual Apple M5 Pro / Metal; the Metal test records 31
dispatches. Quick integration passes formatting, strict workspace Clippy, release
CLI build, reference smoke and 332 Python tests. See the
retained verification (`artifacts/connected-surface-modeling/README.md`, archived) for
executor scope and exact logs.

Visual review is unavailable because browser use is disabled in Work settings.
The full workspace runtime suite was not rerun. No performance result or complete
finished-canopy acceptance is claimed; optimization remains paused.
