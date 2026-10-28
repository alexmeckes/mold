# Sampled leaves and joined fronds

`leaf_blade` and `frond` append deterministic, triangulated **open sheets**.
They have no thickness, volume, closed-solid Boolean suitability or botanical
growth simulation. Use a double-sided rendering material when both sides must
be visible. Construction uses the configured recipe executor; topology planning
and publication validation remain on the CPU. Optimization is paused.

## Leaf blade

`LeafBladeParams` has 2..64 authored `stations`, an `up` direction, `tip`
(`pointed` or `rounded`), and `material`. Each station has world-space f64
`position`, full `width`, signed `camber` and `twist` in radians. Interior and
initial widths must be positive. A pointed last station has exactly zero width
and camber; its position is the actual tip. A rounded last station has positive
width and starts an additional deterministic semicircular cap: four appended
centerline samples, with widths following cosine and forward offsets following
sine, extend by half the final width along the last authored tangent. The two
margins together have eight cap edges. The authored last station is therefore
not the rounded leaf's final extent.

The initial tangent and `up` establish the width direction as their cross
product. The normal is width cross tangent. At interior stations, the tangent
is the normalized sum of neighboring unit segment tangents. The previous
**untwisted** width projects into each new tangent plane. Right-handed absolute station twist
rotates that transported width around its tangent (toward the negative normal); camber raises the center
ridge along the resulting normal while leaving margin positions unchanged.
Curl is authored through the sampled centerline. Adjacent segment tangents must
have positive dot product; adjacent twists differ by at most pi/2, and absolute
twists are bounded by 32pi. Up cannot be parallel to the initial tangent.

Each nonterminal cross section has left margin, center ridge and right margin.
Two triangle bands join consecutive cross sections. UV0 U is 0, 0.5 and 1 across
the blade; V is normalized sampled centerline arclength, including the rounded
extension. The tip has U=0.5 and V=1. Roles are `faces`, `blade` and `tip`; `tip`
contains the final two triangles. The result is one connected disk with one
boundary loop, unless validation rejects its folds, contacts or intersections.

## Joined frond

`FrondParams` defines an `origin`, `direction`, `up`, positive `length`,
`rachis_width` and signed `arch`. The rachis centerline is
`origin + unit(direction)*length*s + normal*4*arch*s*(1-s)`, for s in [0,1].
Width is unit(direction cross up), and normal is width cross unit(direction).
This is an explicit sampled arch, not an analytic smooth-surface guarantee.

`leaflet_pairs` is 1..16. `paired` places that many leaflets on each side at
shared station positions; `alternating` distributes the same total count over
successively alternating sides. Attachment centers are evenly spaced between
`start_fraction` and `end_fraction`, strictly inside (0,1). For a single paired
station, its center uses start_fraction. `root_span` is axial distance along the
main direction. Root intervals must stay strictly separated and clear both
rachis ends; they are real rachis boundary edges shared with the leaflets.

`leaflet_length` measures the root midpoint to pointed tip. `forward_angle`
rotates the outward width direction toward the local root-edge tangent; its
range is +/-pi/3. `leaflet_width` measures the middle section along that tangent.
The middle section lies halfway to the tip, raised by `leaflet_camber` along the
local rachis normal. `taper` is in (0,1] and linearly scales tipward leaflets'
length, middle width and camber from 1 to taper. Root span is unchanged. Each
leaflet has three triangles: two joining its root edge to the middle section,
and one ending at its pointed tip. Every leaf shares an edge with the rachis;
there are no disconnected cards or hidden coincident attachment faces.

Frond roles are `faces`, `rachis`, `leaflets`, `left_leaflets`, `right_leaflets`
and `leaflets.N` in deterministic authored placement order (left then right for
paired stations). Rachis UV0 spans its width and normalized axial position;
each leaflet uses its own U=0..1 cross section and V=0..1 root-to-tip chart.
The attachment UV discontinuity is intentional. Full validation rejects wide,
curled or crowded leaflets that touch or intersect: parameters do not imply an
automatic collision-free botanical layout.

## Bounds, attributes and checks

All geometry arithmetic uses authored f64 controls until ordinary f32 vertex
placement. Nonfinite directions, zero segments, collapsed distinct represented
vertices, degenerate triangles, represented triangle reversals relative to their
authored normals, and invalid represented intersections reject atomically.
Leaf blades have at most 202 generated vertices and 266 triangles; fronds have
at most 228 vertices and 226 triangles. Existing source geometry and attributes
are preserved exactly. New triangles use the explicit material and meaningful
UV0; no UV1 or color channels are invented. There is no randomness.

Focused model tests check disk connectivity, edge incidence and winding, physical
widths and rounded extent, UV ranges, deterministic output, source preservation,
attachment roles, taper, invalid controls, intersection rejection and represented
collapse. CPU tests do not establish actual GPU execution or backend agreement.
