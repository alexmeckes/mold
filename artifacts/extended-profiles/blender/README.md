# Recorded complete endpoints and shared composition

This preserves the six-case 2026-10-24 run from
`artifacts/local/extended-endpoints-final-20261024`. It includes unchanged summary
and case comparison reports, fixtures, Blender logs, native stage snapshots and
`.blend` assets, kernel source OBJ files, protocol responses, and CPU/GPU stage
mesh records. The executable is intentionally excluded. `inputs/` preserves the
exact hashed comparison and Blender worker scripts.

The recorded driver invocation was:

```sh
python3 scripts/blender_composition_compare.py --binary artifacts/local/extended-profiles-binary-final-20261024/mesh-cli --out artifacts/local/extended-endpoints-final-20261024
```

Each case also records its exact Blender background command in `summary.json`.
The driver used Blender **5.1.1**, explicit kernel CPU reference execution, and
actual wgpu recipe construction on **Apple M5 Pro / Metal**, with CPU logical
planning and validation. Scales are **0.5, 1, 2**, each at **0° and 90°**.
All seven raw CPU/GPU stage records per case matched exactly: **42 mesh pairs**.
The frozen CLI SHA256 was
`757a103f3e4e486faa230f59c72e185e42ef1e421f878c0a28324887fa4680f8`.
Recorded commands describe this historical run; never rerun them over retained
outputs. Use a fresh ignored directory for another attempt.

This is a separate **cut → bevel → directional shell → bend → subdivide**
comparison. It does not establish equivalence between Blender and the new
`quad_profile_network_extended` operation. Native operators include BMesh bisect,
bevel, a separately recorded matching interior exclusion, directional extrusion
and translation, SimpleDeform bend, and Catmull–Clark subdivision. Directional
extrusion is not normal-offset Solidify equivalence.

Complete, untrimmed bevel endpoint differences are retained before the independent
shared-interior composition:

| Complete bevel | Native Blender | Kernel |
| --- | ---: | ---: |
| Vertices | 30 | 26 |
| Edges | 49 | 43 |
| Quad faces | 20 | 18 |
| Derived triangles | 40 | 36 |

At unit scale and 0° rotation, sampled native-to-kernel distance has maximum
**0.036611660749109806**, RMS **0.007704963506789218**; reverse distance has
maximum **0.0517767071723938**, RMS **0.008956080611016413**. These use vertices,
triangle edge midpoints and centroids against represented target triangles. They
are not continuous Hausdorff bounds. The complete endpoint surfaces and topology
are explicitly **not equivalent**. All full meshes remain available; the report
does not conceal endpoints by relying solely on the shared trimmed fixture.

The separate shared interior has 12 faces and 20 vertices. Its cage positions and
oriented polygon incidence match through the compared composition within the
recorded bounds; the largest reported position difference across all scales,
orientations and stages is **4.76837158203125e-7**. Derived triangle topology
differs after beveling, so matching quad cages do not imply identical represented
triangulated surfaces. Stage reports retain UV0 and seam differences; constant
RGBA, material 0, flat shading and zero creases match, while UV1 is absent in both.
No continuous surface, cross-backend portability, universal modeling equivalence,
or performance claim follows from these fixtures.

This frozen binary predates the later circuit output-role alias fix. These files
record geometry and comparison evidence, not validation of the final CLI's alias
publication. The final workflow audit separately checks the latest CLI.

Large JSON files use reproducible gzip (level 9, zero timestamp, empty embedded
filename). Summary/comparison reports remain plain JSON. `retention.json` maps
every original file to its retained path and records original/stored SHA256 hashes
and byte counts. Decompression reproduces the original bytes exactly. Native
`.blend` files are asset evidence, not executable binaries.
