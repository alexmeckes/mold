# Precise convex solid union

[Interactive bracket](viewer.html) · [API guide](../../docs/precise-solid-union.md)
· [Exact results](summary.json)

![Angled bracket](bracket.png)

Two separately authored convex blocks are joined using private rigid tool
placement, then that placement is edited once. The result is one welded closed
solid with both operands' materials, colors and UV channels preserved.

The two states pass on explicit CPU reference and **Apple M5 Pro / Metal**, with
exact mesh/attribute and GLB equality. Independent union volumes are `113/32`
and `467/128`; the largest measured error is `2.6645352591003757e-15`. Both states
have 40 vertices, 113 edges, 75 faces and Euler characteristic 2.

Six focused tests pass: three geometry tests, one document edit/recovery test
with one positive native roundtrip, and two CLI discovery/session tests. They
cover source-bound rejection, unsupported inputs, unrelated geometry and edge
ordering, fields, editable controls and atomic failure. Formatting passes.
[Command records](checks.json) include exact commands and build settings.
Root reviewed the actual Metal export as static geometry; this is not a
material/UV appearance certification.

The initial geometry tests exposed rounded-ring triangulation failure. Union
now opts into the existing exact rational ring triangulator; original fixture
coordinates and precision guards stayed fixed. Initial failure logs are retained
alongside the final passes. This was focused verification, not a full workspace
suite or exhaustive history matrix. Optimization remains paused.

Both inputs must be convex. Concave inputs, containment, disjoint/touch-only
results, coplanar facets and original vertex/opposite-plane incidences reject.
The result can be concave and therefore ineligible for another union. Exact
clipping/topology run on the CPU; the configured executor constructs position
recipes. No performance or general Boolean claim is made.

[evidence.tar.gz](evidence.tar.gz) retains requests/responses, check logs, frozen
example and checker, source patch/new source files and exports. The
[manifest](archive-manifest.json) records member hashes;
[metadata](metadata.json) binds the base revision, runtime changes and CLI hash.
No executable, build cache, worktree or native-history matrix is retained.
