# Extrude a polygon between two planes

Use a `plane_capped_profile` drawing for a solid with vertical side walls, a
planar top and a planar bottom. Either plane can slope in both X and Y.
The footprint is a counterclockwise polygon in XY. Each optional hole has a
unique ASCII name and clockwise polygon. Use 3–64 vertices per loop and up to
eight holes. Names start with a letter, may include digits and underscores,
and have at most 48 characters. The name `outer` selects the outside loop. The hole passes through both caps.

If you need the files beside the drawing, use `--out .` in the commands below
and `--source native.mesh.json` for the revision. Run
`python3 -m mesh check-receipt --receipt revised-receipt.json` in that folder
for the delivered hashes and a summary of the recorded checks.

Each plane is `[intercept, x_slope, y_slope]`. At each XY corner its height
is `(intercept + x_slope*x) + y_slope*y`. Supply lengths in metres and
dimensionless slopes. Every top corner must sit strictly above its lower
counterpart. Shape, precision and size checks run before publication.

Save this example as `drawing.json`. It makes a wedge with an off-centre
rectangular through opening.

```json
{
  "kind": "plane_capped_profile",
  "outer": [[0,0],[2,0],[2,1],[0,1]],
  "holes": [{"name":"vent","points":[[0.2,0.2],[0.2,0.6],[0.7,0.6],[0.7,0.2]]}],
  "lower": [0,0,0], "upper": [0.3,0.1,0.05],
  "tolerance": 0.000001, "volume_tolerance": 0.000001, "max_triangles": 64
}
```

```sh
export PYTHONPATH=sdk/python
python3 -m mesh draw --spec drawing.json --reference --binary target/release/mesh-cli --out ORIGINAL
python3 -m mesh edit-profile-corner --source ORIGINAL/native.mesh.json --loop vent --index 2 --expect .7 .6 --to .8 .6 --reference --binary target/release/mesh-cli --out EDITED
```

Use fresh output directories. `edit-profile-corner` guards the selected
corner and audits the original drawing. It edits the retained XY coordinate,
then checks the regenerated top and bottom at the new location. Select the
outside boundary with `--loop outer`, or use the name of a hole. The index is
zero-based in the authored order. Use [a named dimension edit](drawings.md)
to change a coordinate bound to a parameter or a named plane coefficient.

If only the selected corner should move while its shared parameter continues
to drive it, add `--local-offset` (Python: `local_offset=True`). For each bound
coordinate that changes, the edit adjusts its affine offset and preserves its
parameter name and scale. Both expected coordinates must match the original
resolved XY, and the edited expression must reproduce the requested value
exactly at the current parameter value. Later parameter changes still move
the corner with its original scale.

The retained native action triangulates the caps. The Rust CPU verifier in
`mesh-cli` evaluates the supplied polygons and planes independently and checks
the actual export, including the side walls around each opening. The drawing
policy computes the expected volume by integrating the difference between the
planes over the footprint and subtracting every hole.
The drawing and checks support straight polygon segments, including concave
outer boundaries and different numbers of corners per hole.

To favor better-shaped cap triangles, add `"cap_triangulation": "quality_ears_v1"`
to the drawing. The constructor ranks eligible triangles by their worst shape
across the authored and represented lower and upper caps, including tilted caps.
It preserves every authored corner, hole, wall and precision guard. This is a
deterministic greedy choice, not a guarantee of a minimum angle or optimal mesh.
Use [explicit mesh-quality limits](mesh-quality.md) to assess the result.

Omitting this field (or using `"legacy_first_ear"`) retains the existing policy.
The chosen policy remains part of the saved program and drawing through edits.
The quality option requires a binary supporting its native capability; older
binaries reject it. Changing policy can change cap faces and their identities,
so resolve face selections again after such a change.

To check the clearance through a hole or the thickness between caps, give
the drawing named `material_probes` in world metres. The export check
intersects its actual triangles along each line. [Example for the wedge above](material-intervals.md)

To author a literal elliptical footprint or opening in Python, use the shared
[`polygon_loop`](profiles.md) helper. For example, use
`outer=polygon_loop((.15, .08), segments=16)` and
`holes=[{"name": "opening", "points": polygon_loop((.06, .03), segments=16,
clockwise=True)}]` in the ordinary drawing above. The returned XY lists remain
normal editable polygon coordinates in the saved drawing; the helper adds no
new retained drawing kind. Rotation is about the ellipse center and preserves
the angle-zero anchor when winding changes.
