# Root visual review

Root inspected the actual Apple M5 Pro / Metal authoring cage through the
standalone viewer from the frozen paired workflow. These are actual browser
screenshots, not generated illustrations.

- [Isometric cage](metal-cage-isometric.png): the concave border and branch share
  the panel, the branch reaches the physical left boundary, and the upper groove
  has finite rounded cap contours.
- [Top cage](metal-cage-top.png): the outlet mouth, curved transitions, interior
  rows and high-valence terminal pole are visible. The irregular shoulder layout
  and central fan remain explicit limitations, rather than uniform quad flow.

The original viewer was
`http://127.0.0.1:64399/authored-finishing-final-both-1/gpu/cage/viewer.html`.
The retained [cage viewer](../workflow/gpu/cage/viewer.html) is its exact copy.
Visual review complements geometric, topology, attribute and intersection checks;
a screenshot alone does not prove manifoldness or continuous surface quality.

Root also reviewed the actual 8,544-quad Metal finish in
[wireframe](metal-smooth-wire.png) and [shaded](metal-smooth-shaded.png) views.
The branch remains connected to the sheet edge, both groove ends are finite,
and no visible cracks appeared in these views. Waviness remains around the
junction and adjoining collar; the fixed-target numerical reports retain those
regressions. The smooth wireframe also makes the nonuniform support layout clear.

The original finished viewer was
`http://127.0.0.1:64399/authored-finishing-final-both-1/gpu/smooth/viewer.html`.
Its [retained viewer](../workflow/gpu/smooth/viewer.html) is an exact copy. The
shaded finished view was left open as the user-facing deliverable.
