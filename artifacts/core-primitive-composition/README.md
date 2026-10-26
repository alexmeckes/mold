# Core primitive composition evidence

This milestone broadens existing ordinary modeling operations: attributed basic
inset, planar explicit-diagonal inset/extrude caps, and triangle/quad normal or
frame-based region extrusion. Optimization remains paused.

The [frozen fixture manifest](../../docs/examples/core-primitive-composition/manifest.json)
and [feature guide](../../docs/core-primitive-composition.md) define the scope.
The baseline used commit `b97b6075321f934a17d46bedacd5055a15f46efe` and immutable
CLI SHA-256 `104d1b5bed1569dd6182edbeff7e42500196dee4f1a9f0cb4df4cac43bdf10d1`.
Its [reference report](baseline/summary.json) records three passing workflows and
two rejected chains: optional-channel basic inset and triangle normal extrusion.
The authored bridge-shell extension remains an expected precision rejection.

The [first new-binary attempt](first-attempt/failure.json) gets past attributed
inset but exposes the original planar-box bevel rejection at protected seams.
The original fixture and its final invariants are retained unchanged. A separately
authored bevel-first variant checks a supported edit order; it does not complete
the original acceptance gate. Overall workflow acceptance therefore remains partial.

Retained protocol and mesh files larger than 100 KB are losslessly gzip-compressed.
Each `files.json` maps original paths to retained paths and records the uncompressed
SHA-256. Baseline viewer/GLB copies are omitted; its JSON evidence is retained.
Final workflow exports and viewers are retained. Binary executables are not versioned.

[Final CPU/Metal results](workflow/summary.json) record five completed workflows
and one original rejection per executor, with exact successful stage meshes and
GLB exports. The final report remains partial.

Root review and final verification are recorded in [verification.md](verification.md).
These checks establish bounded composition and recovery, not general operation
compatibility, surface-fidelity acceptance or performance scaling.
