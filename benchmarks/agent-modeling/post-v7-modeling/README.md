# Modeling fixes after confirmation v7

The seventh held-out comparison won one of six pairs and took 20.69% longer
at the paired median. This follow-up addresses observed failures and scripting
overhead. [Completed comparison](../confirmation-results/v7/README.md)

## Changes

- Plane-capped profile triangulation chooses ears with positive orientation in
  both authored f64 and represented f32 coordinates. The original handwheel
  contour now builds with its exact source coordinates and existing guards.
- `indexed_cage` drawings compile authored polygons and retain their independent
  panel, volume and contact checks from one declaration. Local coordinate and
  named dimension edits check the full saved source and target before editing.
- SDK program errors include bounded nested failure details in their message.

## Correctness evidence

The original handwheel drawing and impeller coordinates were taken from the
retained v7 submissions. Both initial and revised models pass on CPU reference
and Apple M5 Pro Metal, eight stages total. Each delivery passes a receipt check,
fresh-process native reopening, the original external geometry grader and the
exported contact audit. Corresponding CPU and Metal OBJ hashes match. Edits
retain document identity, advance one revision and preserve the source file.
The handwheel changes four target Scalar coefficients. The impeller changes
eight coordinates. [Replay results](result.json) · [Driver](replay.py)

Two initial handwheel cap triangles have positive area of about 2.43e-10 square
metres. Their Gram determinants cancel to zero in the frozen comparison grader,
producing numerical warnings. All reported and recomputed distances are finite.
A supplemental cross-product barycentric calculation preserves every maximum
and acceptance outcome. Individual differences stay below 3.62 nanometres,
against the case's 3 millimetre tolerance. The frozen grader is preserved.
[Numerical review](numerical-review.json)

Focused checks passed 44 Python modeling tests, 11 transport tests, two mesh-model
and five mesh-document profile tests. The release build, formatting and diff
checks passed. This replay measures correctness. [Check record](validation.json) ·
[Native artifacts and reports](replay-evidence.tar.gz)

## Timed development follow-up

The subsequent fixed three-case development batch missed its threshold. The
impeller finished 13.90% faster than Blender, while terrain took 7.23% longer.
The handwheel was substantially slower and exposed two supervisor re-export
defects. Frozen failures, supplemental repair checks and all paired timings are
retained. Measurement failures now include actual and expected values, and five
focused measurement tests pass. [Complete development result](development-results/README.md)

The next-run supervisor uses the validated full-precision Blender exporter and
an explicit kernel unit sidecar contract shared with both arms. Eight mocked
sidecar checks cover default and explicit units, invalid factors, edited
declarations and frozen propagation. Generated scripts, candidate hashes and
unique role names pass the setup audit. This setup has zero case disclosures.
[Harness validation](harness-validation.json) · [Setup evidence](harness-validation.tar.gz)
