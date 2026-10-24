# Verification executors and evidence

The root orchestrator ran the full `final-gate/` on the pinned Rust toolchain,
including actual Apple M5 Pro/Metal smoke. `test-counts.json` counts only this
successful final run. `initial-gate/` preserves the earlier expected-capability-list
failure; `native-order-correction.log` records its focused correction.

`final-binary/` records root CPU/Metal execution of the complete documented example
after discovery metadata was refreshed: full final meshes and GLB bytes match the
retained workflow, and all junction/turn/end controls are discoverable.
`final-intersections.json` and its compressed protocol record a CPU-derived query
on the saved final Metal snapshot, returning no intersections.

`glb/` contains all twelve Khronos validator reports, each with zero errors and
warnings; `glb-validation.log` records the input paths and counts. Comparator unit
tests and native-capability focused logs are separate. The sibling workflow,
Blender-final and end-quality directories retain their exact commands, executor
labels, source hashes and raw evidence. None of these results establishes a
performance or general cross-backend portability claim.
