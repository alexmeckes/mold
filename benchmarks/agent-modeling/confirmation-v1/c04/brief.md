# c04 — Twin hill terrain with gully

Make one open terrain surface over X=-1.5..1.5 and Y=-1..1, without bottom or side walls. Its Z height is 0.32*exp(-((X+0.65)^2/0.30+(Y-0.25)^2/0.22)) + 0.20*exp(-((X-0.65)^2/0.20+(Y+0.30)^2/0.30)) - 0.10*exp(-(Y-0.35*X)^2/0.025). This creates unequal hills divided by a diagonal gully. Preserve the full rectangular perimeter at those heights, one connected disk, one boundary loop, and upward facing triangles. Maximum 12,000 exported triangles. Bounds and bidirectional physical surface tolerance: 0.006 m.

Follow the common delivery contract supplied by the supervisor: metres, right-handed Z-up, one connected triangulated `model.obj` and editable native artifact. Native polygons and any construction method are allowed. No materials or UV work is requested. Preserve the stated frame. Surface tolerance includes approximation error; use enough geometry to meet it.
