# Isolated coordinate storage probe

Optimization remains paused. This executable experiment does not change model
storage, native checkpoint format, operation guards or configured GPU execution.
It compares representation error against the unchanged shell placement tolerance.

Build from the workspace root with the pinned toolchain and lockfile:

```sh
cargo build --release -p mesh-model --example coordinate_precision_probe
python3 scripts/probe_coordinate_precision.py --out artifacts/local/coordinate-probe-new
```

The destination must not exist. The runner decompresses the nine frozen dimensional
cages and the minus-ten-degree cage without rewriting retained evidence. It writes
a complete two-skin target catalog for every cage, input hashes and summaries.
The frozen plus-ten-degree coarse-placement rejection does not produce a cage and
is not included in this shell catalog.

The initial storage stage independently reconstructs the centered 0.0625 shell: public face
triangulation supplies area-weighted incident normals; the minimum source,
ideal-front, ideal-back and boundary-rim triangle altitudes and thickness supply
each vertex's local feature. Coordinate error is compared to feature times 2e-6,
the existing `boundary_extrude::represented` placement bound. It records ideal
skin orientation and incident-normal conditioning failures separately. That initial stage does not run complete shell contact, closed-incidence or represented-triangle checks; the private candidate stage below adds those checks. Production field remapping and shell publication remain unimplemented in the prototype. Passing storage error alone is insufficient for shell publication.

Four representations are compared across all generated targets: world f32,
canonical f64, a single persistent f64 object origin with f32 offsets, and
per-source-vertex persistent f64 anchors with f32 offsets. The latter represents
a different data model from one frame per mesh. Every original source position
has an exact anchored zero-offset representation; the unchanged source's full
serialized semantic payload is checked. This includes fields, connectivity and
existing boundary coordinates. Target records are persisted as explicit IEEE bit
patterns in JSON integer arrays and decoded exactly. Clients must handle u64
losslessly; these records are not a native checkpoint extension.

The translation controls add 1024 or one million to each ideal coordinate and
origin after constructing the frozen target. They test storage translation
sensitivity, not recomputation of a translated source. Source/operand magnitude
failures of the unchanged feature-times-1e8 conditioning bound are reported
separately and remain failures even when offset storage passes. Canonical f64
retains the computed binary64 target; this does not establish exact real-valued
geometry or eliminate ill-conditioned geometric constructions.

The current `PolyMesh` stores `[f32; 3]` vertices. Position recipes store f32
matrices, offsets and weights, and the GPU executor packs source, recipe and
output coordinates as f32 words. Consequently, neither higher-precision option
can pass through today's publication boundary without losing information.
Persistent local storage would require frame-aware logical reads, validation,
recipe I/O and a native capability with replay support. Canonical f64 would
require an equally explicit boundary design; GPU computation need not become
CPU-only, but the existing WGSL recipe format cannot retain f64 targets.
Temporary recentering followed by world-f32 publication has the same nearest-f32
obstruction as direct rounding.

Those restrictions describe the ordinary modeling path. The later, opt-in
[precise modeling boundary](precise-modeling.md) introduces separate f64 logical
geometry, compensated GPU residual recipes and native recovery for dimensional
junctions. Precise shell publication is still unsupported; the frozen shell
probe remains separate evidence.

The first full frozen-shell run is retained under ignored
`artifacts/local/coordinate-precision-matrix-20261025/`. It used the root-built
release executable with LTO disabled; this is CPU arithmetic evidence. Across ten
cages and 6,100 two-sided targets, world f32 violates the placement bound 968
times. The tested first-source-vertex object origin violates it 1,371 times;
this is not proof that every possible object origin fails. Canonical f64 and
per-vertex anchored offsets have zero placement violations. Their worst nominal
coordinate errors are respectively zero against the computed target and
9.31243e-10 model units. The independently reconstructed baseline vertex 42
side-zero target, local feature and placement bound exactly match the retained
kernel diagnostic.

At translation 1024, all 6,100 world-f32 targets violate the placement bound.
Anchored and f64 storage still pass the arithmetic comparison. At translation one
million, four source vertices per cage independently violate the unchanged
operand conditioning guard; this prohibits accepting those translated cases.
No ideal skin orientation or incident-normal conditioning failure was observed in the original ten cages. The initial storage run alone did not clear contact or final represented-triangle audits; the later private candidate run below addresses those separately. The frozen plus-ten-degree production rejection remains.

The completed private candidate experiment below compares reconstructed source-anchored geometry with an f64 canonical candidate, including bounded shell checks and experimental serialization recovery. The next integration question is whether both can pass production-equivalent attribute transfer, remaining robust geometry validation and GPU recipe/native checkpoint roundtrips. Existing f32 `PolyMesh` publication cannot be reused at the end. A
single tested mesh origin provides insufficient evidence for selecting one frame
per object. Existing decimal JSON can retain f64 values with the workspace's
`serde_json/float_roundtrip` feature; opaque bit arrays are not required as a
public API design.

The extended private candidate helper constructs both complete polygon skins and
boundary rims without converting to `PolyMesh`. It clones source face metadata,
retains role/source-face provenance and the original game-attribute payload, and
reverses back-face corner order and UVs. Rim UVs use a fresh unit chart. These
records demonstrate preservation and provenance; they are not the production
shell's full attribute-remapping implementation.

Its separate checks count closed oriented edge incidence, compare all skin and
rim triangle orientation/altitude against the unrounded target, compare paired
thickness, and check nonincident triangle contacts using f64 plane/segment tests
and projected coplanar tests at 1e-12 model units. Contact results are bounded
numerical evidence, not exact predicates; four asserted positive/negative contact
controls exercise transverse crossing, coplanar overlap, separation and shared
edge adjacency. An exactly representable plane shell is also constructed through
the existing reference recipe executor and compared by its complete position
set against the private candidate.

One closed, uncreased Catmull–Clark step compares f64 and anchored candidates,
including indexed topology, triangle altitudes/orientation and exact decimal
serialization recovery. The anchored shell is reconstructed into f64 before this
step; its subdivision results remain f64. This does not test re-encoding each
subdivision result into a new persistent anchor/residual representation.
It deliberately does not implement crease rules, UV or
other attribute interpolation, subdivision contact checking, native editing
history/replay, GPU execution or the native 64 MiB checkpoint bound. Its serialized
candidate is an experimental recovery format only. Existing production guards
remain untouched, including guards that reject the frozen shell targets.

The same executable accepts `--targets CATALOG.json` for the test-only extracted
coarse guide catalog. The ignored model diagnostic obtains every guide from the
same factored ideal-guide function used before the production precision guard;
it does not publish the rejected operation. The frozen plus-ten-degree catalog
contains 225 targets, each with its original source position and actual precision
scale. This mode compares every target and retains the distinction between
representing the coarse guides and passing the subsequent core/final geometry
audits.

The extended executable run under
`artifacts/local/coordinate-precision-full-candidates-20261025/` passed all its
assertions. The separate `audit.json` records a Python assertion pass over the
Rust reports. All ten ideal and ten anchored shells have 610 vertices, 608 quads,
1,216 triangles, Euler characteristic two and zero invalid closed oriented edges.
Both representations have zero detected nonincident contact pairs at the stated
numerical tolerance. Anchored shells have zero triangle or paired-thickness
failures; maximum relative triangle-altitude error is 6.32378e-8 and maximum
thickness error is 2.54098e-9 model units. Decimal serialization recovery is exact
for every complete candidate. The representable plane control exactly matches
all existing reference-shell positions and passes existing model validation.

All twenty one-step uncreased CC candidates have 2,434 vertices, 2,432 quads,
4,864 triangles and closed oriented topology. Anchored versus f64 comparisons
have zero triangle-audit failures and maximum coordinate difference 7.92699e-10.
Both versions recover exactly through decimal serialization. These are private
uncreased subdivision results, without the excluded crease, attribute or contact
checks.

The actual Rust coarse-catalog run confirms all 225 frozen plus-ten-degree guides:
world f32 and the tested single origin each violate placement at five targets;
f64 and per-source anchored residuals violate none. The maximum anchored error is
7.42973e-9. Decimal recovery is exact. No downstream generated-core geometry for
this rejected variant was constructed by the precision prototype.

These results support a private persistent per-source-anchor representation
experiment alongside a canonical f64 candidate. They do not select an engine-wide
representation or establish compatibility with current native/GPU recipe
publication. The new geometry consequences remove one arithmetic uncertainty
for the ten frozen shells; production precision rejection remains unchanged.
