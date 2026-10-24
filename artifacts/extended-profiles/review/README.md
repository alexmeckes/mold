# Geometry and persistence review

Root visually inspected the actual Apple M5 Pro / Metal viewer exports in wireframe,
isometric shaded and top shaded views. `final-smooth-*.png` show the accepted
7,720-quad finite subdivision surface. The recessed square circuit, shared
reinforcement junction, variable attachment arm and open boundary groove remain
visible. This is a planar armor-panel construction fixture, not a finished robot
or an aesthetic-quality benchmark. Finite cap/shoulder shading still exhibits
localized concentration; the independent quality report records its tradeoffs.

The earlier `shell-wire.png` and `shell-top.png` show the initial narrow-border
cage that passed shell validation but failed subdivision precision. They are
historical review evidence, not the final authored border dimensions. The
[subdivision rejection](subdivision-rejection/README.md) records the diagnostic and
unchanged engine bounds.

The final geometry also passes a CPU spatial intersection query on the saved
actual GPU result, with zero intersections, in
[the final API audit](../checks/final-api/gpu/intersections.json). Root checked
fourteen staged GLBs and two final-API GLBs using Khronos glTF Validator; all have
zero errors/warnings. Additional authoring-cage/derived exports are documented
with their separate recovery audit.

The high-detail native save failure is explicitly retained in the original
workflow protocol. Final acceptance uses native persistence of the editable cage
plus its complete recipe, followed by program replacement to derive the finished
surface. No checkpoint size limit was raised and no editable program was baked
away to make persistence appear successful.
