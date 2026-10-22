# Feature finishing and reinforcement

An editable attributed equipment housing combines a blind status pocket finished
at its mouth and floor, a rounded support-lip aperture, a fitted cover/gasket,
two raised mounting pads, a routed top groove and an underside reinforcement rib.
Optimization remains paused.

The fixture keeps the initial UV1 and color authoring before topology edits. A final
body color pass applies the body finish and exposes a count-checked complete body
selection for assembly export; earlier output memberships do not automatically grow
to include subsequent generated faces. Independent model tests exercise varying
colors through each feature before any final paint operation.

The program exposes hatch half-width, cover clearance, finish width, pad height and
groove width. Geometry is planned on the CPU, constructed by the configured recipe
executor and validated before publication. `verify.py` explicitly compares actual
GPU and reference executors and records the backend.

Reproduce from the repository root with a fresh output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/feature-finishing/verify.py --out artifacts/feature-finishing/verified/new-attempt
python3 artifacts/feature-finishing/audit-geometry.py artifacts/feature-finishing/verified/new-attempt
python3 artifacts/feature-finishing/audit-export.py artifacts/feature-finishing/verified/new-attempt
python3 artifacts/feature-finishing/export-exploded.py artifacts/feature-finishing/verified/new-attempt
python3 artifacts/articulated-game-assets/view-glb.py artifacts/feature-finishing/verified/new-attempt/housing-exploded.glb --title 'Equipment housing · finished features'
python3 artifacts/articulated-game-assets/verify-godot.py artifacts/feature-finishing/verified/new-attempt/housing.glb artifacts/feature-finishing/verified/new-attempt/housing-expectations.json --project artifacts/feature-finishing/verified/new-attempt/godot-import
```

`build-fixtures.py` regenerates the checked-in program and manifests. Verification
refuses an existing destination. See [verification](verification.md) for exact results,
limits, failed attempts and retained evidence.
