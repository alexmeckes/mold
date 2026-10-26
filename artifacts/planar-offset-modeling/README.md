# Planar offset modeling evidence

The frozen concave armor outline with a slot → two trim bands → two closed
extrusions passes on explicit CPU reference and actual **Apple M5 Pro / Metal**.
Complete stage meshes and exported GLB bytes match exactly. Width regeneration,
preview/discard, replay, atomic rejection, undo/redo and native continuation pass.

See the [final workflow](workflow/summary.json) and [root verification](verification.md).
Independent band areas are 8.5 and 12.75 at widths .25 and .375; volumes after .5
extrusion are 4.25 and 6.375. Both planar and solid stages have two components and
Euler characteristic zero. Miter, bevel and sampled-round controls, narrow-neck
splitting and disappearance also pass.

Root verification passes **135 distinct focused Rust tests**, including actual
Metal tests, plus **174 Python tests**, formatting, strict workspace Clippy and
reference integration smoke. The complete workspace runtime suite was not rerun.

[Source fixture and frozen gates](../../docs/examples/planar-offset-modeling/README.md)
are unchanged from the [reference-only baseline](baseline/summary.json), which
rejects discovery of the new operation. The earlier [workflow attempt](workflow-1/summary.json)
passed before a seam-preservation correction and is retained separately.
Failed test/lint attempts and their corrections are documented in the review.

The new APIs are profile_offset_joined and profile_offset_band. General contours
remain bounded; topology events use the orthogonal miter arrangement. New planar
charts and uniform colors are supported, not arbitrary field remapping. Attributed
profile extrusion preserves authored per-corner fields and unrelated components.
See [feature semantics](../../docs/planar-offset-modeling.md).

Large JSON/protocol files are losslessly compressed. Each files.json maps original
paths to retained paths and records uncompressed SHA-256 values. No executable is
committed. Earlier retained milestones are unchanged. Optimization remains paused.
