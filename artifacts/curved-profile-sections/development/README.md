# Development rejection probes

`centered-matrix.log` records twelve centered-shell probes using the final common
Hermite fade policy and wall-knot depth 0.15625. All reject existing precision or
triangle-reversal checks. `probe.rs` is the temporary test body used with the
curved-profile integration fixture; it is not a standalone executable or a
permanent test. It was removed before the final workspace gate.

`rejected-layouts.json` also contains earlier experiments. The `wall-*` and
`probe-2` entries used the abandoned width-dependent fade prototype; do not
attribute those opposed-normal failures to the final common-fade contract.
The three `*-probe.jsonl` entries used narrow end rows at 0.25 and failed the
existing subdivision f32 bound. The accepted receiver uses row fraction 0.5 and
a solid rib on a pre-shelled body. These samples do not prove all other layouts
must fail.
