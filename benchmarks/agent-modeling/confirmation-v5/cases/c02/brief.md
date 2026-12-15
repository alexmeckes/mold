# Bent eight-sided tree trunk

Case c02. Family: Natural environment prop.

Model one solid low-poly bent tree trunk, without roots, branches, bark relief or foliage. Five horizontal regular octagonal cross sections are specified by (centre X, centre Y, Z, circumradius):

| centre X | centre Y | Z | radius |
| --- | --- | --- | --- |
| 0.00 | 0.00 | 0.00 | 0.21 |
| 0.08 | -0.02 | 0.35 | 0.19 |
| 0.20 | 0.03 | 0.70 | 0.16 |
| 0.10 | 0.10 | 1.05 | 0.13 |
| -0.04 | 0.13 | 1.35 | 0.09 |

Every octagon has its first vertex in +X from its own centre; subsequent vertices advance counterclockwise in XY by 45 degrees. Join corresponding vertices of successive octagons by straight edges, making planar facets. Close the bottom and top with flat octagons. Preserve the individual bends and taper breaks; do not smooth into a different curve.

Metres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Keep all specified planar facets and sharp corners. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance 0.004 m; maximum 4000 exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor's common protocol. No materials, UVs or rendering required.
