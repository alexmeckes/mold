# Closed features and wall-mounted power unit

This milestone combines a hollow body, closed perimeter groove, five through
vents, an underside closed reinforcement rib preserving vent holes, two attached
edge flanges and four mounting holes. A live component selection defined before
these edits supplies the final assembly export. Optimization is paused.

- [Program](power-unit-program.json), [assembly](assembly.json),
  [export materials](export-options.json), [geometry contract](geometry-contract.json).
- `build-fixtures.py` regenerates deterministic input fixtures.
- `verify.py --out NEW_DIRECTORY` exercises actual GPU/reference equality,
  resize/replay/native/history, atomic failure and complete component export.
- `audit-geometry.py DIRECTORY` independently checks volume and feature geometry.
- `audit-export.py DIRECTORY` audits actual GLB triangle ownership, orientation,
  UV/color associations, split normals and material values.

See [verification.md](verification.md), the [exported GLB](verified/attempt04/power-unit.glb)
the [editable native checkpoint](verified/attempt04/document.json.gz),
and [interactive viewer](verified/attempt04/power-unit-viewer.html). New evidence
must use a fresh directory; retain earlier failed attempts for context.
