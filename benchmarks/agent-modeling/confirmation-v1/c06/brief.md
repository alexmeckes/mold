# c06 — Scalloped hanging cloth flag

Make one open cloth flag surface, without thickness. Width X=-0.60..0.60. For 0<=u<=1 define bottom(X)=-1+0.12*cos(3*pi*(X+0.60)/1.20), Z=u*bottom(X), Y=0.09*u*sin(2*pi*(X+0.60)/1.20)+0.025*u^2. The top edge u=0 is a straight pinned line at Y=Z=0; the lower edge is scalloped and depth waves increase toward the bottom. Preserve the two side boundary curves and the scalloped bottom. One connected disk, one boundary loop; front normals generally +Y. Maximum 10,000 exported triangles. Bounds and bidirectional physical surface tolerance: 0.004 m.

Follow the common delivery contract supplied by the supervisor: metres, right-handed Z-up, one connected triangulated `model.obj` and editable native artifact. Native polygons and any construction method are allowed. No materials or UV work is requested. Preserve the stated frame. Surface tolerance includes approximation error; use enough geometry to meet it.
