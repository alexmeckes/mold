# Revolve and the flanged-bushing workflow

Revolve turns an isolated planar profile around an explicit axis. The first contract
supports full turns and capped partial turns, producing polygonal approximations of
rotational solids. Optimization remains on hold; this milestone makes no throughput
or scaling claim.

## Operation contract

```json
{
  "kind": "revolve",
  "face": 5,
  "axis_origin": [0, 0, 0],
  "axis_direction": [0, 1, 0],
  "angle_degrees": 360,
  "segments": 16
}
```

The source must be an isolated single-boundary planar face. Other faces may exist
but may not share its vertices. The finite, nonzero axis direction is normalized;
the axis must lie in the profile plane. Profiles must stay on one radial side of
the axis. Crossing the axis rejects. Named inner profile boundaries are not yet
supported by revolve: a bushing's bore is defined by the inner radial edge of its
cross-section, not by a hole within that cross-section.

Angles are positive and at most 360 degrees. `segments` is the number of angular
intervals over the requested angle, bounded from 3 to 64. A full turn is exactly
360 degrees and shares the initial ring's vertex IDs at closure. It never creates
a second coincident seam ring. Partial turns add a cap at each end. Exact axis
vertices share a single pole ID across all rings; collapsed axis edges produce no
side faces, and sides adjacent to a pole become triangles.

Axis contact must form one connected boundary chain containing at least two
vertices. Isolated point contact and separated axis-contact chains reject. Pole
membership uses exact dyadic arithmetic on the represented f32 coordinates and
axis; near-axis vertices are never silently snapped onto it. Plane/axis eligibility
uses a relative 1e-5 tolerance, separately from exact pole classification.

The source face is consumed. Its initial-ring vertex IDs are reused, while generated
vertices and faces receive fresh IDs. Unrelated components and their attributes
remain unchanged. Existing validation rejects non-manifold fans, self-intersection,
unrepresentable geometry and unsupported numerical cases before publication.

## Outputs, attributes and programs

| Face role | Meaning |
| --- | --- |
| `faces` | All generated faces |
| `sides` | Swept boundary surfaces |
| `surfaces.edge_i` | Surface swept by source boundary edge i |
| `start_cap`, `end_cap` | End faces for a partial turn; empty for a full turn |

Edge indices refer to the actual source face corner order after profile creation.
They are deterministic for a fixed profile topology; they are not geometric names
that survive arbitrary reordering of input vertices. The bushing program assigns
materials through these outputs to distinguish the bore, body and flange.

The source material is inherited by all generated faces. Caps preserve source
corner UVs with winding changes applied consistently. Each swept source edge gets
an angular U parameter and its own edge-local V parameter from zero to one.
Full-turn closure keeps
the UV discontinuity in per-corner attributes, with shared geometric vertices.
Source edge seam/crease flags transfer to corresponding rotated ring edges.
Every generated shared edge with a UV discontinuity is marked as a seam, including
boundaries between edge-local charts and cap borders.

`SelectionOperation::Revolve` requires exactly one selected face. Program
`Edit::Revolve` uses scalar expressions for axis components and angle; segment
count is a literal integer. Parameters re-evaluate the construction program from
its immutable base. Failed edits preserve the published mesh, parameters, history
and revision; generated selections must be resolved again after successful edits.

Native documents advertise `revolve_v1`. Genuine earlier checkpoints upgrade on
load. A checkpoint containing revolve commands or programs cannot remove that
capability, including commands retained only in history or the request ledger.
The capability is based on recorded operations, not guessed from mesh shape.

## Execution and numerical limits

Owned Rust code plans connectivity, determines winding and prepares sampled affine
rotation matrices. Existing GPU position recipes evaluate those rotations and
construct face corners. Full readback and CPU validation remain required before
publication. No additional GPU shader or optimized dispatch path is needed.

Rotation coefficients and output positions use f32. These are faceted meshes, not
exact analytic surfaces. Axis eligibility, pole classification and representability
have explicit checks in the implementation; validation uses the existing exact
represented-coordinate surface-contact predicates and bounded planarity checks.
Supported input may reject when its sampled output cannot meet those contracts.

The axis origin is canonicalized near the source profile before computing affine
offsets. Each nonpole recipe is evaluated with the ordered f32 arithmetic and
compared with an independent f64 Rodrigues rotation about the requested axis.
Coordinate error above `2e-6 * profile_extent` rejects before allocation. This guards
against silently distorting otherwise valid geometry when an equivalent axis origin
is far along the axis. It is a bounded numerical check, not an exact-construction
certificate; GPU readback still undergoes the normal publication validation.

## Acceptance workflow

The bushing program (`artifacts/flanged-bushing/bushing-program.json`, archived) starts with
a six-corner cross-section in XY and revolves it around Y. It creates an open bore,
a larger flange and a smaller body with a shoulder. The workflow edits radii and
height, rejects axis crossing atomically, recovers, saves/reopens and edits again,
then exports a native checkpoint, OBJ and an inspection viewer. A separate partial
turn checks closed caps and the corresponding sampled volume.

For N intervals over angle theta, the stepped bushing's expected faceted volume is:

```
V = (N/2) * sin(theta/N)
    * (flange_radius^2 * flange_height
       + body_radius^2 * (height - flange_height)
       - bore_radius^2 * height)
```

Theta is in radians. A 180-degree turn with 16 intervals has finer angular sampling
than half of a 360-degree turn with 16 intervals; their faceted volumes differ.

The deterministic JSONL controller checks actual GPU execution, volume, closed
topology, through-bore rays, named materials, UVs, atomic failures, persistence and
OBJ roundtrip. It is not a live-language-model success-rate benchmark.

```sh
cargo build --release -p mesh-cli
python3 artifacts/flanged-bushing/driver.py
cargo test --release --workspace
```

The driver records one attempt and refuses to overwrite an existing report.
See verification (`artifacts/flanged-bushing/verification.md`, archived) and
report (`artifacts/flanged-bushing/report.json`, archived) for results.

The later [sweep](sweep-and-constructors.md) and [solid modeling](solid-modeling.md)
slices implement open sweeps, matched lofts and bounded convex-input Booleans. Smooth
fillets, holed-section revolve and exact curved geometry remain outside this contract.
