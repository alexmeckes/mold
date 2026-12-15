# Modular corridor wall

Build an editable game environment assembly in metres, X across, Y depth, Z up.
The wall is 6 m wide (centred on X=0), 3 m tall (floor z=0) and has a centred
1.6 m clear doorway 2.2 m high. Use separate closed rectangular solids for
left and right infills (floor to door head) and one full-width lintel above.
All three occupy y=-0.10 to +0.10.

Fit three equal-width rectangular facing panels to each infill on the front.
Panel backs at y=-0.10, fronts at -0.14, bottom z=0.10, top z=2.10.
Within each infill allow a 0.05 m reveal at both ends and 0.05 m clear gaps
between adjacent panels. Keep the doorway clear. The nine pieces must remain
individually addressable in the export. Use one native editable source and a
self-contained GLB with standard metre coordinates and glTF Y-up. Named
objects are welcome; the grader uses geometry. Maximum 500 drawn triangles,
dimension tolerance 0.002 m. Submit initial/wall.glb and initial/wall.blend
(Blender) or initial/wall.mesh.json (kernel).
