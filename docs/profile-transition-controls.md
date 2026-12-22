# Profile transition controls

Optimization remains paused. Two new operations add local topology and shape controls
without changing the replay behavior of `quad_profile_network` or
`subdivision_patch_fair`.

## Structured profile collars and taper poles

`quad_profile_network_refined` takes the same independently selected planar face
patch, embedded tree graph and optional station targets as
[connected profile networks](quad-profile-networks.md). Its `params` envelope is:

```json
{
  "profile": {
    "width": 0.3125,
    "floor_width": 0.25,
    "depth": 0.25,
    "support": [],
    "max_displacement": 0.25,
    "stations": [],
    "cap": {"kind": "taper", "length": 0.25}
  },
  "floor_collar": 0.0625,
  "shoulder_collar": 0.03125,
  "cap_pole": 0.5
}
```

Both collars are positive physical distances in the source plane, independently
controlled. The floor collar inserts an inner contour while retaining the original
floor rail. The shoulder collar inserts an expanded outer contour and a regular
quad row between the profile and the triangulation-derived shoulder transition.
Widths are offsets along each run's section; corner miters and finite cap chords
are not constant geodesic offsets.

The floor collar must be smaller than every floor half-width and, for tapered
endings, smaller than the taper length. The shoulder collar must not exceed any
outer half-width. The expanded contour must also fit the source patch and pass
all existing contact, precision, convexity and topology checks. A collar that
collides with another branch or the source boundary rejects.

For tapers, the inset front retreats from the unchanged tip and samples the
original affine ramp depth. `cap_pole` optionally places the two interior
valence-three vertices of each supported taper cap at a fraction along its
center-to-inset-corner diagonals. Its range is `[0.25, 0.75]`; it requires taper
caps with unsplit five-corner cells and convex represented templates. Unsupported
explicit pole placements reject instead of silently using a different template.
Use `null` for other caps or automatic legacy cap handling.

The original floor/outer rails, source perimeter outside a true outlet, and
unselected geometry remain fixed. Output roles include the existing `floor`,
`walls`, `shoulders`, `profile_N`, `runs`, `caps`, `tapers`, `junctions`, `turns` and
`mouths`, plus:

| Role | Meaning |
| --- | --- |
| `floor_collar` | Quad row between the inner contour and original floor rail; also included in `floor` |
| `shoulder_collar` | Regular quad row outside the original outer rail; also included in `shoulders` |
| `shoulder_transition` | Remaining shoulder fill beyond the regular collar |
| `vertices.floor_collar`, `edges.floor_collar` | New inner contour |
| `vertices.shoulder_collar`, `edges.shoulder_collar` | New expanded outer contour |
| `vertices.cap_poles` | Explicitly controlled taper poles, empty without `cap_pole` |

`profile_0` still identifies the original floor rail. Additional authored support
profiles and the original outer rail retain their profile numbering. Face roles
cover the replacement patch, not the entire connected body. The two collars may
form annuli; a collar role is not automatically a valid fairing disk.

The inherited source limits are 4,096 faces, 16,384 vertices, 32,768 edges and
16,384 triangles. The local patch has at most 256 convex quads, the embedded tree
has 1–32 edges and degree at most four, and at most one leaf opens through a true
boundary mouth. Conservative generated-topology limits include both new collars;
output is bounded by 8,192 faces and 32,768 vertices/triangles. Fields are sampled
from the same coherent source chart; unselected attributes remain exact.

## Crease-aware finite patch fairing

`subdivision_crease_fair` extends the bounded
[patch fairing](subdivision-patch-fairing.md) workflow to authored crease rails.
It accepts a 4–64-face explicit-diagonal quad disk with at most 81 vertices,
complete interior fans and at least one free interior vertex. Pins are a separate
vertex target. Parameters remain `strength`, `iterations`, `tolerance` and
`max_displacement` with the existing f32 solver contract.

The objective uses actual one-pass semi-sharp Catmull–Clark masks. It omits
residual centers on positive crease vertices/edges so intentional sharpness is
not itself a smoothing target. All positive-crease endpoints stay fixed.
Fractional creases and dart endpoints also freeze their incident support vertices,
preserving their evaluated rail vertex and edge samples. Source crease weights
must lie in `[0,1]`. Too many fixed supports can leave no solvable region and reject.

The solver must reduce both the represented bending measure and its weighted
objective, converge within the authored tolerance, and pass the existing motion,
precision, winding and contact audits. An ineffective or fully fixed patch rejects; planar irregular tessellation can
still have a reducible finite graph-bending measure. Topology, fields, boundary and caller pins remain
unchanged. Additional vertex roles `crease` and `protected` distinguish rail
endpoints from the full automatic support set; `pinned` remains the caller's pins.

Use `character_surface` kind `inspect_subdivision_crease_fair` with an
`expected_revision` for a CPU-derived prospective report before publication.
This is finite patch fairing, not analytic limit-surface locking or joint
position/frame/view target fitting. For the latter, see
[constrained subdivision modeling](constrained-subdivision-modeling.md).

## API and recovery

Both operations are available through direct model operations, named-selection
edits and Scalar construction programs. Discover their exact request shapes with
`describe_operation`; use `schema` for program and inspection variants. Profile
controls preserve authored f64 values through JSON and Scalar evaluation; fairing
solver controls retain their existing f32 representation. Use named outputs and
count-checked targets rather than generated numeric IDs.

Both require the appended native capability `profile_transition_controls_v1`,
including uses in current content, undo/redo history and abandoned receipts.
Old operations retain their original contracts and native capability names.
Topology and fairing are planned on the CPU; publication uses the configured
recipe executor and subsequent CPU validation. No performance claim follows
from these modeling additions.

## Receiver workflow

The [receiver example](examples/transition-receiver.jsonl) refines the raised rib
with a floor collar of `0.09375`, a shoulder collar of `0.0625`, and an initial
cap-pole fraction of `0.375`. Each six-face taper disk is then faired separately
with a motion radius of `0.0625`. The cap poles are deliberately left free, so
fairing can change their authored placement. Pin them when their positions must
remain exact; that requires a larger fairing disk with other free vertices.
The shallow channel keeps the original network
operation. Both features retain their original widths, depths and end positions;
the shell remains centered with thickness `0.0625`, followed by the original
rigid orientation, bend and finite subdivision.

Not every valid refined cage is a valid shell input. Narrow collar trials on this
receiver failed the existing feature-relative f32 shell-placement checks, and
refining the shallow channel also produced unsupported shell inputs. No precision
bound was relaxed. The refined-network operation's local validity does not promise
compatibility with every downstream shell or deformation.

Run the complete workflow in a new directory:

```sh
python3 scripts/verify_profile_transitions.py --out artifacts/local/my-profile-transitions
```

The driver independently checks the original cross-sections, ramp area, outlet,
retained source fields, shell normal offsets and bend geometry. It checks fairing
against a fixed source normalization and verifies exact protected positions. The
receiver's cap disks themselves have smooth interior fans; separate model/GPU
regressions exercise binary, fractional and dart crease constraints inside fairing
patches. The driver compares actual CPU and GPU snapshots/exports and tests preview,
replay, regeneration, undo/redo and native continuation.

Its surface comparison samples both pre-shell one-pass subdivision surfaces on
identical physical XY lattices. It reports ramp-height error, transverse variation
and finite normal variation separately. These measurements do not establish a
continuous or analytic limit-surface bound, and adding support rows need not improve
every normal-variation statistic.

See the recorded receiver verification (`artifacts/profile-transition-controls/verification.md`, archived)
for fixed-view images, all quality statistics and exact validation results.
