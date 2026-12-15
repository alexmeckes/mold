# Faceted padded kneeling mat

Case c03. Family: Interior furnishing prop.

Model a closed solid padded mat with a shaped faceted top. Its XY domain is X=-0.60..0.60 and Y=-0.40..0.40, and the flat bottom is Z=0. The top height is Z=0.08+F(X)+G(Y). F and G are continuous piecewise linear functions with these knots:

| X | F(X) |
| --- | --- |
| -0.60 | 0.00 |
| -0.30 | 0.06 |
| 0.00 | 0.09 |
| 0.30 | 0.04 |
| 0.60 | 0.00 |

| Y | G(Y) |
| --- | --- |
| -0.40 | 0.00 |
| -0.20 | 0.02 |
| 0.10 | 0.07 |
| 0.40 | 0.00 |

Use linear interpolation separately in X and Y. The additive height creates twelve planar top regions, with hard ridges at function slope changes. Close the four vertical perimeter walls down to the bottom. Keep the top's full shaped relief; no smoothing, stitching, legs or materials. Any tessellation reproducing these planar regions is acceptable.

Metres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Keep all specified planar facets and sharp corners. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance 0.003 m; maximum 4000 exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor's common protocol. No materials, UVs or rendering required.
