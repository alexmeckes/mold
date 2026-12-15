# Wedge-depth oval mooring link

Case c03. Family: Nautical prop.

Model a solid oval mooring link with varying thickness with an open through hole. Outer XY polygon vertices are (0.55*cos(a),0.36*sin(a)); inner XY polygon vertices are (0.35*cos(a),0.19*sin(a)), where a=2*pi*i/12, i=0..11. Both are exactly straight-edged dodecagons, not smooth ellipses. The bottom is flat at Z=0; the top is the inclined plane Z=0.12+0.10*X, so its thickness varies across X. Make both annular surfaces, the outer vertical wall and the inner vertical hole wall. Keep this top slope; a uniform-thickness extrusion is incorrect. The hole remains unobstructed between these two surfaces. The result is one connected closed genus-one material boundary. No spokes, chain neighbours, bevels or markings.

Metres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Preserve all specified physical planes and creases. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance 0.003 m; maximum 4000 exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor's common protocol. No materials, UVs or rendering required.
