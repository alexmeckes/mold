# Curved armor cover with surface attachments

[cover.json](cover.json) retains three independent ordinary part documents: a
closed faceted cover, one fastener source reused by six surface-driven instances,
and one rectangular mounting bracket. The cover instance and explicit surface
pattern target frame are identity. There are no staging translations or implicit
instance-based geometry dependencies. Optimization remains paused.

The cover program samples a cubic with endpoints `(-2,0,0)` and `(2,0,0)` and
interior controls `(-0.8,0,curvature)` and `(0.8,0,curvature)` at 12 fixed intervals
(13 stations). A capped sweep of a `0.08 × 2.0` m rectangle, with profile up along
Y, gives a closed cover with 0.08 m normal thickness and 2 m width. Surface targets
use the actual `cover.outer_walls` named face output, count-checked to exactly
96 triangular faces. This is a bounded polygonal arch, without analytic smooth
curvature or a finished armor claim.

Six seeds are the Cartesian product of X `[-1.50,-0.17,1.18]` and Y `[-0.65,0.65]`,
all at Z `2`. Directional projection along `-Z`, with maximum distance `3` m,
finds the current represented cover. Hit-triangle normals orient local Z outward;
projected world X sets local X, with zero roll. Ambiguous projections reject. Each
fastener is an unchanged `0.12 × 0.12 × 0.10` m box centered at local `(0,0,0.05)`;
its placement has an authored 0.06 m normal standoff, leaving a positive gap.

The cover's geometry-derived `mount` socket projects the seed `(0.52,0.13,2)`
using the same policy and a 0.08 m normal offset. The bracket source is an
unchanged `0.16 × 0.22 × 0.12` m box centered at `(0.03,0,0.08)`, with an authored
`anchor` socket at `(0.03,0,0)`. Its instance explicitly snaps `anchor` to the
cover's `mount`. Its bottom is 0.02 m above its source socket, making the intended
cover/bracket gap 0.10 m. No surfaces are welded or intended to touch.

One atomic shared parameter edit changes curvature `0.6 → 1.0`. The cover source
regenerates, all six projections re-evaluate against the new target revision, and
the derived socket and snapped bracket follow. Fastener and bracket source mesh
content, IDs, attributes, document identities and revisions remain exact.

Run from the workspace root after building the current CLI separately:

```sh
python3 scripts/verify_surface_asset_attachments.py --out artifacts/local/my-surface-asset-attachments
```

The driver never builds the binary and refuses an existing output directory. It
uses explicit CPU reference construction and freezes its fixture, comparison
gates and executable hash before modeling. Failed attempts retain their
transcript and failure report. Outputs include baseline/edited HTML viewers,
GLBs, assemblies, contact reports, a baseline native checkpoint, final source
meshes, the JSONL transcript and `report.json`.

Independent Python arithmetic evaluates every authored cubic station and square
sweep ring. It intersects vertical seeds with the resulting top facets, derives
outward normals and frames, and checks every attachment corner and world bound.
Contact reports expose ordered source vertex triples for their contact and normal
triangles. The oracle uses these triples to reconstruct barycentric points and
cross-product normals from current source positions. Triangle indices belong to
the selected target domain; they are never treated as indices into the complete
part triangulation. The current source revision scopes every face and vertex ID.

Fixed gates are `1e-5` for represented positions, normals, frames, bounds and
clearance distances, `1e-6` m³ for source volumes, and `1e-12` for barycentric and
represented-triangle reconstruction arithmetic. Unit axes are compared using the
original frame gate. The driver checks closed oriented incidence, Euler
characteristics, every source vertex, actual exported GLB POSITION streams and
node transforms, and reuse of one mesh by all six fastener nodes. Authored seed
to facet-boundary margins and footprint extents are recorded independently.

Read-only preview must identify the changed cover, seven moved attachments and
the changed socket while preserving published meshes, inspection, attachment
reports and assembly exactly. Two selected static clearance pairs are inspected:
cover/`fasteners[0]` must exceed `0.05` m, with an independently expected `0.06` m
gap, and cover/bracket must exceed `0.09` m, with an expected `0.10` m gap. The
chosen footprints remain inside their selected facets in both variants. One
undo/redo cycle and one native reopen followed by the same curvature edit must
recover exact source meshes, assembly, retained definitions and contact reports.

This example covers six explicit directional samples, hit-triangle normals and
one derived socket on a faceted cover. It does not certify all-pairs clearance,
swept motion, welded attachment, mechanical fit, arbitrary curved surfaces or
smooth-normal interpolation. Inspection and clearance are CPU diagnostics;
construction here uses CPU reference. No actual GPU, performance or visual
acceptance is implied. See [asset patterns](../../asset-patterns.md),
[local parts and sockets](../../local-parts.md),
[shared parameters](../../parametric-assets.md) and
[assembly clearance](../../assembly-clearance.md) for the surrounding contracts.
