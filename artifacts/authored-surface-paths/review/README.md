# Actual Metal visual review

Root inspected the final Apple M5 Pro / Metal output in the in-app snapshot viewer.
The authoring cage has **719 vertices / 678 quads**; the derived closed finish has
**5,746 vertices / 5,744 quads**. The saved views are:

- [Cage, top wireframe](metal-cage-top-wire.png)
- [Cage, shaded isometric](metal-cage-isometric.png)
- [Finish, top wireframe](metal-finish-top-wire.png)
- [Finish, shaded isometric](metal-finish-isometric.png)

The rounded concave border and shared branch remain connected, with the separate
upper groove visible. The cage has coarse facets and a high-valence interior pole;
the finite subdivision rounds the silhouette and softens the transitions. Profile
rows are dense while the interior fill is sparse. This is a construction fixture,
without a claim of production-ready subdivision flow. Shell wireframe views can
show both sides of the thin sheet.

The [retained cage viewer](../workflow/gpu-run/gpu/cage/viewer.html) and
[finished viewer](../workflow/gpu-run/gpu/smooth/viewer.html) preserve the complete
snapshots. [review.json](review.json) records source and screenshot hashes and the
actual executor. The final finished viewer is also left open in the browser.

Independent topology, source-field, recovery, spatial-intersection and finite
quality checks are reported in [verification](../verification.md). A visual review
does not certify absence of intersections or analytic surface continuity.
