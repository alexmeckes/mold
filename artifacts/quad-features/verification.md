# Additional quad-feature verification

The final [driver report](report.json) passed across **37 public JSONL requests in three GPU sessions**, all on Apple M5 Pro / Metal. No engine errors occurred in the final run. The generated report retains its pre-review “pending” visual field; the subsequent [parent visual review](visual-review.json) records the completed inspection.

| Feature | Verified behavior | Artifacts |
| --- | --- | --- |
| Rounded edge | Sheared box with width0.4, eight-segment circular profile. Flat/smooth snapshots have identical positions/triangles; 24 triangle normal arrays change. Two end caps remain flat. | [Flat viewer](rounded/flat.html), [smooth viewer](rounded/smooth.html), [flat image](rounded/flat.jpg), [smooth image](rounded/smooth.jpg) |
| Warped quad | One logical face, four vertices, two triangles; stored `one_three` diagonal. Exported OBJ triangles exactly match the declared diagonal. Inspector confirms four corners and the diagonal. | [Viewer](warped/warped.html), [selected face](warped/selected.jpg), [native](warped/warped.json), [OBJ](warped/warped.obj) |
| Dissolve | Two coplanar triangles merge into one logical four-corner face. Boundary is unchanged, internal logical edge disappears, OBJ retains a four-corner polygon. | [Before](dissolved/triangles.html), [after](dissolved/quad.html), [before image](dissolved/before.jpg), [after image](dissolved/after.jpg) |

Every example directory retains commands, responses and stderr plus native/OBJ/HTML snapshots. Normal rendering and exports were visually inspected; images come from the actual snapshot viewer.

## Attempt accounting

There were **two recorded feature-driver attempts**. [Attempt 1 report](../quad-features-attempt-01/report.json) and [traceback](../quad-features-attempt-01/driver-error.log) are retained with its original driver/JSONL/exports. Its fixture compared cap vertex Z coordinates for exact equality after weighted f32 evaluation, so it failed cap classification although the engine requests had succeeded. The corrected fixture tests cap Z spread within1e-6; the second attempt passed. No production code change or evidence overwrite was used to resolve this fixture error.

[Full milestone verification](../quad-enclosure/verification.md) · [API and limits](../../docs/quad-and-hard-surface-modeling.md)
