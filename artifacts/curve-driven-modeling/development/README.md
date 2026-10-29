# Development attempts before source freeze

These are developmental diagnostics, not the final frozen workflow. No engine
precision, topology or resource guard was weakened and no tolerance was changed.

`oracle-assumption-attempt` records the first reference baseline and read-only
curve diagnostics. Construction succeeded. The Python mesh oracle rejected the
curb at expected point `[131.56, -0.05, 0]`: nearest-position error
`0.00999999865889549` exceeded the unchanged `0.0002` bound. The oracle had assumed
that closed sweeps used the open resource sweep's local-X up axis and cubic
analytic derivative. The closed consumer instead inherits the existing polyline
sweep: initial up is local Y and tangents bisect neighboring unit chords.
Correcting this assumption against the recorded mesh yields maximum curb error
`7.735498286365328e-6` and volume error `2.3228323956236974e-6`, within the original
bounds. This attempt had five right-side posts and did not reach recovery checks.

`baseline-geometry-check` records a second reference construction with four
right-side posts, clearing the authored rail opening. Every source-space station,
section, frame, volume, topology, opening and sampled vertical-gap check passed.
Maximum position error is `7.735498286365328e-6`, volume error
`2.3228323956236974e-6`; the measured one-axis opening clearance is
`0.2543548583984374`, above the fixed `0.2` bound. This was baseline-only and did
not run recovery, edit regeneration or GPU comparison.

Both developmental assembly manifests used source Y as their presentation up.
Before final source freeze, the assembly presentation was corrected by the exact
rigid rotation `(x,y,z) -> (x,-z,y)`, matching the repository viewer's Z-up model
and the exporter's existing Z-up-to-glTF-Y-up root conversion. Source controls,
source meshes and independent source-space geometry expectations were unchanged.
The final verifier additionally checks every resolved presentation frame.

No visual review or final acceptance is established by these development files.
