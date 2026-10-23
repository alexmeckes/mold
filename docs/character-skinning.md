# Editable character skinning

`mesh_model::character_skin` derives deforming character snapshots and real skinned
GLB assets from an editable polygon cage. It is separate from the [rigid assembly
hierarchy](articulated-game-assets.md). These are CPU derivations; the source cage remains
unchanged and modeling still uses the explicitly configured executor.

## Binding and correspondence

`bind(source, revision, bones, weights)` creates a serializable `Definition`. Bones
contain a unique name, an optional preceding parent index, and a proper rigid
`assembly::Frame` in parent-local rest space. Multiple root bones are allowed.
Each source vertex has one influence set, in ascending source `VertexId` order.
Bind and weight editing merge repeated bones, remove zero entries, and normalize
finite nonnegative weights. Each vertex must retain one to four positive influences.
Exceeding four bones rejects; there is no implicit pruning or unweighted vertex.

The binding retains the caller's source revision, vertex count, topology fingerprint,
and complete source-content fingerprint. The topology fingerprint includes ordered
vertex/face identities, polygon loops, holes and represented triangle correspondence.
Content includes the rest positions, shading and attributes. Both fingerprints use
specified FNV-1a 64-bit bytes and are deterministic identity guards, not cryptographic
hashes. `validate` rejects a changed revision or content. Clients must carry revisions
losslessly as u64 and retain the definition together with its native cage checkpoint.

`rebind` is an explicit way to accept rest/revision edits when the fingerprinted
vertex and triangle correspondence still agrees. It retains weights, morph offsets
and animation poses as authored; it does not retarget their artistic meaning.
Topology changes require new authored weights or `transfer_weights`.

The standalone definition is versioned ordinary JSON (`version: 1`) with JSON Schema derives; unknown versions reject. It contains
bones, weights, sparse morph targets and clips, so editing a definition and validating
it also supports clip creation. It has no hidden session state and never turns the
source mesh into a rigid assembly.

## Weight and shape edits

`edit_weights` accepts unique, count-bounded ordered vertex indices and replacement
influence sets. `set_morph` adds or replaces a named sparse target. Each delta contains
one live ordered vertex index and a finite bind-space position offset. Repeated
indices in a target reject. An omitted morph weight is zero; authored finite weights
have magnitude at most 16. Targets blend additively before skinning.

`transfer_weights(source, source_revision, definition, target, target_revision,
max_distance)` finds the nearest point on an actual represented source triangle
using the owned spatial index. It interpolates source weights using that triangle's
barycentric coordinates, normalizes and checks the four-bone bound. It rejects
out-of-distance hits and ill-conditioned barycentric solves. Queries are approximate
f64 calculations with deterministic tie handling; their results are not exact
predicates. This is surface projection, not an automatic anatomy-aware transfer.
The target receives the source skeleton, its own new binding and transferred weights.
Source morphs and clips are cleared because their vertex correspondence has changed.

## Posing and reports

`Pose.local_transforms` is either empty (rest transforms) or contains one absolute
parent-local rigid transform per bone. It is not a list of additive Euler rotations. Accepted near-orthonormal
`Frame` rotations are character-specifically canonicalized through one normalized,
represented f32 quaternion, shared with exported node/animation rotations. Tiny
authored scale/shear within `Frame` validation tolerance is discarded. CPU world
matrices and inverse binds use that canonical rotation and its actual matrix
inverse, accounting for quaternion rounding. Ordinary assembly `Frame` semantics
are unchanged.
`deform` first blends morphs in bind space and then computes linear blend skinning:

```text
posed_vertex = sum(weight * posed_world * inverse(rest_world) * morphed_vertex)
```

The output is a derived triangle snapshot with positions, triangles, split corner
normals, UV0, UV1, colors, materials and a `PoseReport`. Triangulation uses the rest
cage's stored correspondence, allowing a polygon to become nonplanar while posed.
Normals are recomputed on that triangle snapshot with source smoothing and crease
boundaries. UVs, colors and material assignments retain the source corners. Invalid
finite geometry remains inspectable; collapsed triangle normals are zero.

The report includes:

- Collapsed triangles (posed double-area no greater than 1e-10 of rest double-area).
- Reversed triangle orientation relative to the blended transformed rest normal.
  A whole-body rigid turn does not count as reversal. This is a local fold indicator,
  not a volumetric element Jacobian or an anatomy-aware inversion certificate.
  An almost-zero blended reference normal is reported as undefined orientation.
- Maximum bidirectional edge stretch over represented triangle edges, including
  triangulation diagonals. A collapsed edge makes the metric unavailable. The
  report does not impose an artistic stretch tolerance.
- Oriented closed-topology status and signed rest/posed triangle volumes. Volume
  on an open surface is reported algebraically and has no enclosed-volume meaning.
- The existing exact represented-f32 triangle-contact audit, with at most 64
  diagnostics. Pair-budget failure is reported as unavailable, never as a pass.
  Collapsed triangles make the contact audit unavailable. Diagnostic face IDs belong
  to the derived triangle snapshot; triangle indices refer to the output triangles.

`geometry_valid` requires no collapsed/reversed/undefined triangles and a completed
contact audit with no illegal contact. It does not certify acceptable stretch,
volume preservation, anatomical quality or continuous motion. LBS can lose volume
and produce twist artifacts; dual-quaternion skinning, muscle simulation, automatic
weight painting, IK, constraints and corrective-pose solvers are not implemented.

Clips contain strictly increasing nonnegative time keys and full poses. Sampling
uses STEP interpolation, clamped to the first/last key. Checks apply only to evaluated
keys/poses; there is no swept-volume or continuous-time collision claim.

## GLB export and limits

`character_skin::glb` uses the existing PBR exporter and emits actual glTF 2.0
`JOINTS_0`/`WEIGHTS_0`, a skin with inverse bind matrices, hierarchical bone nodes,
seam-split morph `POSITION` and `NORMAL` targets, target names, and STEP translation,
rotation and morph-weight animation channels. Bones and mesh share the exporter's
Z-up to Y-up scene conversion. The export pivot must be zero; author the intended
local origin before binding. PBR materials, texture references, UVs and colors use
the existing [game asset exporter](game-assets.md).

The exporter rejects invalid clip keys and invalid unit-weight morph targets. It also
audits the encoded f32 inverse-bind payload against CPU positions for rest, every
clip key and each unit morph, using a minimum-rest-edge-relative pose error bound
of 2e-6. Large bone translations that require cancellation beyond that represented
precision reject even when the CPU rest pose is valid. This audit describes the
encoded mathematical transforms; downstream renderer arithmetic is not certified.
It does not test every possible morph combination. Exported morph normals blend
linearly, and renderer skin normals follow glTF skinning; these can differ from the
CPU report's recomputed normals. Tangent morph deltas are not emitted, so large
shape changes may require tangent regeneration in the downstream tool, especially
with normal maps. No renderer or engine playback compatibility claim is implied by
structural GLB validation.

Morph blends and bone hierarchy transforms accumulate in f64. Final positions must
stay within 1e6 and meet a minimum-rest-triangle-edge-relative f32 error bound of
2e-6. An active aggregate morph component that disappears after final f32 conversion
rejects. Source coordinates, local bone translations and morph offsets are also
bounded to magnitude 1e6. These checks reject unrepresentable edits rather than
reporting them as successful deformation.

Bounds: at most 100,000 cage vertices, 200,000 derived triangles, 256 bones, four
influences per vertex, 64 targets, one million sparse deltas total, 32 clips and
1,024 total keys. Dense exported morph expansion is capped at eight million split
corners times targets. All geometry and scalar inputs must be finite. These are
resource bounds, not performance claims; optimization remains paused.
