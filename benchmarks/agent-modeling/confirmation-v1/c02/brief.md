# c02 — Hollow quarter-turn conduit

Make a hollow 90-degree pipe elbow, one closed connected material surface with an open bore at both ends. The centreline is C(a)=(0.45*cos(a),0,0.45*sin(a)) for 0<=a<=pi/2. Outer tube radius 0.075; bore radius 0.055. A ring point is ((0.45+r*cos(t))*cos(a), r*sin(t), (0.45+r*cos(t))*sin(a)), 0<=t<2*pi, using r=0.075 outside and r=0.055 inside. Join outside and inside with flat annular end faces at a=0 and a=pi/2. No plugs. Maximum 6,000 exported triangles. Bounds and bidirectional physical surface tolerance: 0.003 m.

Follow the common delivery contract supplied by the supervisor: metres, right-handed Z-up, one connected triangulated `model.obj` and editable native artifact. Native polygons and any construction method are allowed. No materials or UV work is requested. Preserve the stated frame. Surface tolerance includes approximation error; use enough geometry to meet it.
