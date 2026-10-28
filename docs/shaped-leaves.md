# Explicit asymmetric leaves, lobes and serrations

`shaped_leaf` appends one deterministic triangulated **open sheet**, with explicit
physical left and right margin controls. It has no thickness or closed volume.
Use a double-sided render material when both sides should be visible. This is a
sampled outline constructor, not surface growth, a botanical simulation, an
implicit shape solver or a random leaf generator. Optimization remains paused.
The existing `leaf_blade` API and its geometry semantics remain unchanged.

Discover the direct operation and program action with `describe_operation` for
`shaped_leaf`; the program action has `kind` and `params`. Continuous coordinates,
widths, fractions, camber and twist remain authored f64 through Scalar programs.
Counts, authored span indices and the tip enum are literal topology choices.

## Authored outline

`stations` contains 2..64 `ShapedLeafStation` controls: `position`, `left_width`,
`right_width`, `camber` and `twist`. Widths are separate **centerline-to-margin
physical distances**, not full widths or multipliers. For example, left 0.4 and
right 0.2 produces a 0.6-wide asymmetric section. The center ridge is raised by
signed camber along the local normal; its position along the width is unchanged.

`outline` contains up to 128 `LeafOutlineSample` controls. Each addresses an
**authored** `span` between station N and N+1 and a strictly interior `fraction`.
At that fraction, position, camber and twist interpolate linearly from the span's
end stations, while `left_width` and `right_width` are the explicit physical
margin distances. The resulting boundary consists of straight edges between
samples. Broad excursions and narrower intervening samples form lobes; repeated
alternating peak/valley widths form serrations. Different left/right values can
place teeth on just one margin or make unequal lobes. No smoothing, hidden noise,
rounding or automatic boundary subdivision changes those landmarks.

Samples can be supplied in any order. Construction sorts by span and fraction;
duplicate fractions within a span reject. Named `outline.N` outputs retain the
original authored sample index. Outline samples must have strictly positive
left and right widths, including valleys: cutting a notch through the centerline
is outside this disk contract. Root and intermediate station widths are also
positive. A pointed final station has both widths and camber exactly zero.
Adjacent authored centerline segments must be nonzero, with positive neighboring
unit-tangent dot products; authored twist changes cannot exceed pi/2. These
checks run **before** refinement, so additional samples cannot bypass a sharp
turn or excessive twist. Nonadjacent repeated center positions are allowed only
when the actual generated sheet remains valid.

## Frames, tips and UV0

The initial width axis is unit(initial tangent cross up). Up must be finite,
nonzero and nonparallel to the tangent. Each sampled row uses the normalized sum
of its neighboring unit segment tangents (one-sided at endpoints). The previous
untwisted width projects into that row's tangent plane and normalizes. If W is
that width and N=W cross T, right-handed absolute twist uses
`W*cos(twist) - N*sin(twist)`; the resulting normal is rotated-width cross T.
The left margin is center minus rotated-width times left_width; the right margin
uses the positive width direction. The ridge is center plus normal times camber.
Curl is authored in the sampled centerline. Frames use **all** refined rows, so
inserting samples can affect transported orientation along a curved path.
Absolute twist is bounded by 32pi.

A rounded final station has positive margin widths. Four deterministic rows
extend its last tangent by radius `(left_width + right_width)/2`: forward offsets
follow sine and each margin width, plus camber, follows cosine. The last row is
one point. Each side therefore forms its own sampled quarter ellipse, preserving
asymmetry, with eight total margin cap edges. The authored final station begins
the cap; it is not the final extent. Pointed tips stop at their authored station.

Each row has left/ridge/right vertices, except the single final tip. Two
triangle bands connect successive rows. UV0 U is 0 at the left margin,
`left_width/(left_width+right_width)` at the ridge, and 1 at the right margin.
The tip uses U=0.5. V is normalized sampled centerline arclength, including the
rounded extension. This preserves the physical asymmetric ridge position in the
flattened width chart. Camber does not change these width coordinates.

Roles are `faces`, `blade`, `left`, `right`, `tip`, `span.N` and `outline.N`.
Left/right contain their respective triangle band. Tip is the final two
triangles. `span.N` contains all intervals in that authored span, including the
rounded extension on the last span. `outline.N` contains the four incoming
triangles ending at that authored sample. Use named, count-checked outputs and
resolve them again after regeneration.

## Separate outline examples

This complete program action describes two broad, unequal lobes separated by a
narrow valley. All margin distances below are authored model units.

```json
{"kind":"shaped_leaf","params":{"stations":[{"position":[0,0,0],"left_width":0.12,"right_width":0.08,"camber":0,"twist":0},{"position":[0,1,0],"left_width":0.4,"right_width":0.25,"camber":0,"twist":0},{"position":[0,2,0],"left_width":0,"right_width":0,"camber":0,"twist":0}],"outline":[{"span":0,"fraction":0.25,"left_width":0.5,"right_width":0.2},{"span":0,"fraction":0.5,"left_width":0.25,"right_width":0.12},{"span":0,"fraction":0.75,"left_width":0.55,"right_width":0.24},{"span":1,"fraction":0.35,"left_width":0.35,"right_width":0.2},{"span":1,"fraction":0.6,"left_width":0.18,"right_width":0.12}],"up":[0,0,1],"tip":"pointed","material":5}}
```

For a serrated version, retain those stations and replace `outline` with this
explicit repeated peak/valley sequence. This changes the boundary geometry,
including each retained tooth tip; it is not a shading effect.

```json
[{"span":0,"fraction":0.2,"left_width":0.38,"right_width":0.18},{"span":0,"fraction":0.3,"left_width":0.25,"right_width":0.14},{"span":0,"fraction":0.4,"left_width":0.4,"right_width":0.2},{"span":0,"fraction":0.5,"left_width":0.26,"right_width":0.13},{"span":0,"fraction":0.6,"left_width":0.42,"right_width":0.22},{"span":0,"fraction":0.7,"left_width":0.27,"right_width":0.15},{"span":0,"fraction":0.8,"left_width":0.4,"right_width":0.2}]
```

## Publication and validation

There are at most 192 authored-plus-outline rows and four rounded extension
rows, giving at most 586 new vertices and 778 triangles. All arithmetic remains
f64 until ordinary f32 placement. Distinct represented vertices must not
collapse. The represented ridge U must stay strictly inside (0,1), and every
represented V interval must remain strictly positive, so extreme asymmetry or
arclength ratios cannot silently collapse a UV band. Every triangle must retain a strictly positive dot product between
its authored and represented normal, without relaxing a precision tolerance.
Full represented-mesh validation rejects degeneracy, self-intersection and
contacts with source geometry. New faces use the explicit material and UV0;
existing positions, faces, UV1, colors, seams and creases remain intact. Invalid
controls or geometry reject without publishing any source change.

Focused CPU tests check exact asymmetric and serrated margin landmarks, analytic
planar area, UV ridge placement, disk connectivity, rounded extent, curl/twist,
source attributes, invalid samples, represented collapse and intersections.
The independent standard-library checker `scripts/plant_leaf_checks.py` exposes
`check_shaped_leaf(params, mesh)` for meshes restored to authored coordinates.
Its world-position and UV tolerances are frozen at 2e-4; it checks complete
physical margin/ridge/tip landmarks, face charts and connected open-disk
incidence. Engine-free calibration tests include separate lobed and serrated
cards and deliberate tooth, asymmetry, UV, tip and connectivity failures.
These CPU checks alone do not establish GPU execution or backend agreement.
