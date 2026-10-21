# Research basis for the Rust mesh kernel

Reviewed October 20, 2026. The three papers address different layers of the proposed system. None establishes the reliability of an AI operating our proposed kernel; that is an implementation and evaluation requirement.

## Dynamic Mesh Processing on the GPU

Ahmed H. Mahmoud, Serban D. Porumbescu, and John D. Owens. SIGGRAPH 2025, ACM TOG 44(4), Article 136.

[Published paper](https://doi.org/10.1145/3731162) · [Open access manuscript](https://dspace.mit.edu/entities/publication/a6d434d1-26ef-4377-808c-321bacec15c3) · [Reference implementation](https://github.com/owensgroup/RXMesh)

Sections 3–5 define a cavity as a connected removal region producing a single hole, followed by replacement elements. Old connectivity and attributes remain accessible during replacement, and callers can reject changes. Patches use top-down face-to-edge and edge-to-vertex connectivity; they omit per-vertex topology. Consequently, disjoint cavities can avoid write conflicts in that representation. This does **not** establish the same property for half-edge storage.

Scheduling uses speculative processing and patch ownership changes. Sections 6.6–7 identify poor parallelism for small/localized workloads, a one-triangle ribbon restriction, and preallocation failures. Section 6 reports best-of-five application timings excluding preprocessing; its surface-tracking experiment disables collision detection.

**Design consequence:** prototype GPU region replacement early, retain one document publisher, and derive parallel write footprints from our storage. Evaluate complete workflow costs and geometry checks separately. The paper does not supply bevel geometry, provenance, or general booleans.

Reading focus: Sections 3–7; Figures 2, 4, and 7. The published PDF includes a cover page.

## I Heart MESH

Yong Li, Shoaib Kamil, Keenan Crane, Alec Jacobson, and Yotam Gingold. ACM TOG 43(5), Article 154, 2024; presented at SIGGRAPH Asia 2024.

[Project and paper](https://iheartla.github.io/iheartmesh/) · [Published record](https://doi.org/10.1145/3662181) · [Compiler branch](https://github.com/iheartla/iheartla/tree/mesh)

Section 4 separates expressions, neighborhoods, cellular sets, and boundary matrices. Element kinds are distinct types, and the language tracks their originating mesh. Membership checks that cannot be resolved statically occur at runtime. Signed incidence supports orientation; unsigned incidence supports neighborhood queries.

Sections 1 and 8 explicitly exclude topology modification and make high performance a non-goal. Section 8.1 shows how sparse storage order and expression association can unexpectedly make local queries scale with mesh size. Differentiation is implemented for the C++ backend; some examples need host-language optimization or gather/scatter code.

**Design consequence:** provide typed, mesh-owned selection sets and explicit oriented traversal. Keep queries separate from device storage; compare neighborhood costs during the GPU prototype. Sparse matrices can be derived views for numerical algorithms. A new mathematical language, compiler, and automatic differentiation system are unnecessary for the first kernel release.

Reading focus: Sections 3.1, 4.1–4.3, 6–8.1; Figure 4; Table 2. The author-hosted PDF contains placeholder publication metadata; the bibliography above uses the project’s final citation.

## MeshCoder

Bingquan Dai et al. NeurIPS 2025.

[Project](https://daibingquan.github.io/MeshCoder/) · [Proceedings paper and appendix](https://proceedings.neurips.cc/paper_files/paper/2025/file/0d094d83efa5ea99f86527ac7207e023-Paper-Conference.pdf)

Section 3 represents shapes with executable Blender programs built from primitives, sweeps, loop bridges, booleans, and arrays. A part-to-code model helps construct object programs containing semantic part information. Appendix A.1 also includes specialized shape generators, so the main five families are not a universal vocabulary.

Appendix A.1.3 filters training pairs by successful reconstruction of every part; evaluation uses the full test split. Reconstruction metrics are Chamfer distance and voxel IoU. Editing demonstrations in Section 4.4 and Appendix A.5 change parameters, shape functions, and resolution. These do not establish persistent component identity or reliable arbitrary local-edit sequences. Section 5 limits the demonstrated scope primarily to manufactured objects.

**Design consequence:** offer compact, composable modeling operations and named parts. Store programs alongside evaluated meshes, and permit targeted parameter changes. Evaluate geometric validity and edit preservation separately from visual similarity. Training a reconstruction model is a possible later consumer of the kernel, not a prerequisite.

Reading focus: Sections 3–5; Figures 3 and 5; Appendices A.1, A.3–A.6, especially dataset filtering and the actual editing examples.

## Decisions that remain ours

The architecture and implementation plan specify new engineering choices: GPU-resident polygon storage, candidate branching, stable document identities, revision checks, transactional persistence, provenance resolution, bounded commands, validation levels, and a repeated-edit benchmark. Packed half-edges and patch connectivity remain competing prototype layouts. These choices are proposals to test, not results demonstrated by the papers.

The first design experiments must answer:

1. Can one mutation mechanism preserve topology, corner attributes, identities, and undo across several genuinely different operations?
2. Can operation outputs remain usable after upstream parameters change, with explicit ambiguity when they cannot?
3. Does a compact command interface improve editing success under a controlled comparison with Blender?
4. Which device layout supports local edits, bulk mutation, and parallel candidate branches with useful total latency and bounded memory?
5. Can GPU precision, fallback, scheduling, and validation satisfy the same explicit correctness contracts across supported adapters?
