# Root flare

`root_flare` appends one connected sampled trunk-base surface. With `cap_top`
true it is a closed solid. With `cap_top` false it has exactly one circular
polygonal opening at the trunk collar. Existing source geometry and attributes
remain unchanged. Discover request shape and current bounds with
`describe_operation` before constructing requests.

`origin` is the center of the base plane. `height` extends along positive Z.
`trunk_radius` controls the top collar; `base_radius` is the lower radius before
adding buttresses and must be at least the trunk radius. `rotation` is in radians
about positive Z. Every lobe has a local `angle`, positive `reach`, and an
`angular_width` measured as an angular **half-width** in radians. Inside that
half-width, a lobe adds `reach * cos(delta * pi / (2 * angular_width))^2` to the
base radius; outside it adds zero. Overlapping lobes add their radial reaches.
The result is a single positive-radius star-shaped ring, rather than overlapping
root tubes. Empty lobes produce a circular sampled base.

The angular domain has 8 through 128 `radial_segments`; each lobe's half-width
must lie between one angular sample interval and pi. At most 16 lobes are
supported. `height_segments` is 1 through 16. At each normalized station `t`,
the radius is `trunk_radius + (base_sample_radius - trunk_radius) * (1-t)^2`.
All stations have the same angular samples. The final ring uses the authored
trunk radius directly. This is a polygonal sampling contract, not an analytic
smooth surface or a terrain-conforming root system. Narrower or more detailed
buttresses require more angular samples within these bounds.

Adjacent rings are joined by triangles with a consistent diagonal. Fan triangles
cap the base and optionally the top. This avoids warped ordinary quads and
polygon corner-limit exceptions. The source retains authored f64 controls until
ordinary f32 positions are emitted. Nonfinite or invalid controls, represented
position collapse, reversed ring sectors or inward side triangles reject;
existing topology, precision and resource validation also applies. No epsilon
snapping, coordinate rounding, or relaxed target guards are used.

Face roles are `faces`, `sides`, `bottom`, `top`, and `collar`. `collar` faces
are the final side band; `top` is empty when uncapped. The `collar` edge role
contains exactly `radial_segments` edges around the upper ring, whether capped
or open. It is suitable for a count-checked subsequent boundary connection when
open. A capped flare placed against another trunk is assembly contact; placement
alone does not weld the solids. This operation does not automatically join a
separately generated branch network. Use named outputs after regeneration rather
than retaining generated numeric IDs.

Side UV0 uses angular fraction U and height fraction V. The last sector ends at
U=1 while the shared first angular station begins at U=0, forming one explicit
UV seam without duplicating geometric vertices. Caps use local planar physical
coordinates. New faces use the authored material. Existing UV1, colors, seams,
and crease attributes on the source are preserved.

Focused CPU tests check an independently known sampled lobe's base area and
signed polyhedral volume, opposite edge winding, open-collar boundaries, rotation,
changed lobes, source preservation, maximum sampling and invalid or collapsed
controls. GPU construction requires a separate actual-adapter comparison; CPU
planning alone is not evidence of GPU execution.
