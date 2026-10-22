# Angled profile bevel

`angled_profile_bevel` sweeps an authored stepped profile around a connected
convex planar face rim with nonorthogonal side and termination planes. It is
useful for tapered armor shoulders and retaining ledges. Samples are used
directly, with one straight band per consecutive sample pair. Optimization is
paused. The existing [custom profile bevel](custom-profile-bevel.md) retains its
orthogonal neighborhood contract.

The direct operation takes `edges`, one explicit `reference_face`, positive
finite `width`, and 2–17 normalized `[x,y]` profile samples. The explicit face
fixes orientation. Samples start at `[0,1]`, end at `[1,0]`, stay in `[0,1]`,
move monotonically right/down, and cannot repeat. Horizontal and vertical steps
are supported. For example:

```json
[[0,1],[0,0.75],[0.25,0.75],[0.25,0.25],[0.75,0.25],[1,0]]
```

Coordinates specify **signed perpendicular plane offsets**. If `n` is the unit
outward reference normal, `m` is an incident selected-side normal, `E` is any
point on their original edge, and `P` is a generated sample, then

```text
n · (P − E) = −width * y
m · (P − E) = −width * x
```

Width is therefore a plane offset. On an angled side it is not an equal distance
measured along either source surface: the endpoint surface setback is
`width / sqrt(1 − (n·m)^2)`. In the plane perpendicular to an edge, the unique
sample displacement is

```text
c = n · m
P − E = −width * ((y − c*x)*n + (x − c*y)*m) / (1 − c*c)
```

An optional displacement along the edge fixes the miter at its corner. At a
corner, three unit-normal plane equations determine the shared point: reference
offset `−width*y`, selected side offsets `−width*x`, and unselected termination
side offset zero. This produces compatible sharp miters even when adjacent
selected sides have different dihedrals. Open chains terminate in the original
end-face planes. A complete closed rim has no termination faces. There is no
circular resampling, variable width or rounded corner patch.

The selection contains 1–64 unique connected reference-boundary edges. The
reference face is convex and has at most 128 corners. Touched faces are simple
planar polygons; selected vertices have exactly three incident faces and edges,
with every incident edge locally closed and uncreased. Every touched plane must
support all original source vertices on its inward side. Concave rims, branches,
nontrivalent vertices and incompatible or consuming miters reject.

The reference/side dihedral sine is at least `1e-3`; the absolute determinant of
each three-unit-normal corner system is at least `1e-4`. Face normal magnitude
exceeds `1e-8` times its squared extent. A miter displacement is at most eight
widths. Width is strictly less than one quarter of every incident edge length;
retained corner affine fractions are nonnegative (within arithmetic tolerance)
and strictly below 0.4. Width is never clamped.

Before validation or projection, source budgets are checked: 8,192 vertices,
8,192 faces, 16,384 edges and 32,768 polygon corners. At most 1,105 vertices and
1,024 band quads can be added. The smallest positive normalized profile coordinate
change is at least `1e-6`. The final precision feature is the minimum of those
width-scaled changes and every affected ideal triangle altitude, including
retained end polygons. Ideal altitudes exceed `width*1e-8`; stored triangles
preserve winding and at least 99.9% of ideal altitude. Original f64 targets round
to f32 within `feature*1e-5`. Absolute original source coordinates, uncancelled
placement terms, displacements and ideal targets are bounded by `feature*1e8`.
An exactly representable large translation can reject on conditioning alone.
On fully tilted open chains, rounding collinear retained rail samples can create
a tiny triangulation ear; those final cells also reject rather than being silently
removed or accepted.
Final whole-mesh topology, planarity, represented-triangle contact and intersection
validation runs before publication; rejected edits publish nothing.

Retained faces keep identity, material, shading and their independent affine
UV0/UV1/color fields. Touched charts must be affine over all source corners;
nonaffine charts reject because trimming can change triangulation. A tapered polygonal side's original UVs may need an explicit planar or box UV
projection first. A triangulated constructor's diagonal edges do not satisfy
the trivalent rim contract; use an appropriate polygonal source.
Generated bands inherit reference-face material and shading, use individual local
orthonormal metric UV0 charts, copy those charts to UV1 when present, and receive
the reference face's arithmetic corner-mean color. UV1 and colors must each be
present on both selected-edge parents or absent on both. Generated band boundaries
are seams; split retained seam rails inherit their original seams. Incident
creases reject; untouched edge metadata is retained. Modified faces have
self-provenance; each generated band names both incident source faces.

Named face roles are `faces`, `modified_faces`, `bevel_faces`,
`termination_faces`, and `profile_band_0` through `profile_band_15` as present.
Bands follow sample order from the side endpoint toward the reference endpoint.
There are no edge or vertex roles.

Discover the current contract with
`{"command":"describe_operation","operation":"angled_profile_bevel"}`.
The selection wrapper consumes an edge selection and a separate named reference
face selection. Program edits use separate count-checked edge and exactly-one-face
`reference_face` targets, both resolved again during regeneration. Width and
profile coordinates accept program scalars. Use lossless u64 IDs, revision-scoped
references and named outputs for continuation.

The [runnable JSONL example](examples/angled-profile-bevel.jsonl) constructs a
box, applies a count-checked vertex shear, explicitly reprojects its UV chart,
bevels its entire angled rim, and regenerates width:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/angled-profile-bevel.jsonl
```

Focused model tests independently integrate horizontal sections of a solid with
unequal x/y taper, verify each dual-plane sample and retained termination plane,
and cover closed incidence, selected-order invariance, fields, ancestry,
orthogonal controls and numerical/topological rejection. These are reference
executor checks; they make no GPU execution or performance claim.
