# Tapered cargo-pod hull

Case c01. Family: Vehicle prop.

Model a solid faceted cargo-pod body with four rectangular cross sections perpendicular to Y. Each row gives (Y, left X, right X, bottom Z, top Z), in metres:

| Y | left X | right X | bottom Z | top Z |
| --- | --- | --- | --- | --- |
| -0.80 | -0.24 | 0.24 | 0.14 | 0.36 |
| -0.30 | -0.42 | 0.42 | 0.04 | 0.52 |
| 0.35 | -0.34 | 0.34 | 0.08 | 0.46 |
| 0.75 | -0.16 | 0.16 | 0.18 | 0.30 |

At each station the four corners are (left,bottom), (right,bottom), (right,top), (left,top) in XZ. Connect corresponding corners between consecutive stations with straight edges and fill their planar side panels. Cap both end rectangles. The result has the stated lower and upper taper breaks; it is not a constant extrusion. No fins, cabin, cargo, sockets or bevels.

Metres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Keep all specified planar facets and sharp corners. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance 0.004 m; maximum 4000 exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor's common protocol. No materials, UVs or rendering required.
