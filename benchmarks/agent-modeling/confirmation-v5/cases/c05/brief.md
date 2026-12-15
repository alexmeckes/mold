# Chamfered puzzle block

Case c05. Family: Puzzle gameplay prop.

Model a closed solid blank puzzle block with six main planar faces, twelve flat edge bevel strips and eight triangular corner facets. Let A=0.34 and B=0.26. For each sign combination (sx,sy,sz), where each sign is -1 or +1, there are three vertices: (sx*A,sy*B,sz*B), (sx*B,sy*A,sz*B), and (sx*B,sy*B,sz*A). Join the three vertices belonging to each sign combination as a corner triangle. Each main face X=+/-A, Y=+/-A or Z=+/-A is the square bounded by the four vertices on that plane. Each edge bevel is the planar quadrilateral between the adjacent main squares and the relevant two corner triangles. This defines a symmetrically chamfered cube with a 0.52-by-0.52 main square on each side; all faces point outward. No pips, holes, markings, rounding or separate base.

Metres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Keep all specified planar facets and sharp corners. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance 0.003 m; maximum 4000 exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor's common protocol. No materials, UVs or rendering required.
