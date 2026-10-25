# Frozen curved-section coordinate diagnostic

This independent Python diagnostic reads the unchanged original fifteen-station
mouths and the exact retained 384-face unprofiled background. It requests the
nominal radius 0.125 and signed normal depth -0.5. It never constructs a candidate,
changes source geometry, or evaluates the 2,890-sample quality requirement.

All six radius trims fit their available collar and wall lengths. Nevertheless,
nearest-triangle projection followed by interpolated-normal relief gives lower
mouth wall straightness errors around 2.15e-5, above the unchanged 1e-5 anchor
bound. Original physical 3D wall chord errors and per-sample reconstruction errors
are reported separately. The diagnostic uses each frozen witness's declared
transverse axis; the kernel derives its own global area-frame axis, so these are
independent explanatory measurements rather than an exact kernel-error oracle.

The actual original operation separately rejects at the straight sampled collar
and wall guard. Neither this diagnostic nor that atomic rejection establishes
curved original-panel support or a quality pass. The requested radius fits;
projection-coordinate reconstruction is the unresolved modeling issue.

Reproduce into a new ignored directory from the workspace root:

```sh
python3 artifacts/curved-junction-precision/curved-coordinate-diagnostic/diagnose.py \
  --out artifacts/local/my-fresh-curved-coordinate-diagnostic
```

The script refuses existing output directories and destinations outside
`artifacts/local/`. The report records SHA-256 hashes of all frozen inputs and
reused independent-oracle scripts. `manifest.json` hashes this retained script,
report and README. Retained evidence must not be overwritten by reruns.
