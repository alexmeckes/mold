# Compare an ordinary edit before committing

Use `review_preview` inside a [prepared edit](../../docs/agent-workflow.md).
The SDK asks Rust for a `view` of the base and a `view_preview` of the candidate.
Both snapshots keep Rust's triangle indices, logical edges and corner normals.
The function leaves the token live. Leaving the context without committing
discards the edit.

Install NumPy and Pillow in your Python environment for this optional CPU
renderer. Run from the workspace root with `PYTHONPATH=sdk/python` and a built
`target/release/mesh-cli`. The example raises the top of a box by 0.5 units.
Its silhouette exceeds the example's 10% limit, so the edit is discarded.

```python
from pathlib import Path
from tempfile import mkdtemp
from mesh_kernel import Client
from mesh_visual_review import review_preview, review_views

local = Path("artifacts/local")
local.mkdir(parents=True, exist_ok=True)
root = Path(mkdtemp(prefix="visual-", dir=local))
out = root / "pair"
box = dict(kind="primitive", parameters=dict(kind="box", size=[2, 2, 2]))
top = dict(source=dict(kind="query", query=dict(kind="normal", direction=[0, 0, 1],
                                               min_dot=.999)),
           entity_kind="face", min_count=1, max_count=1)
raise_top = dict(command="apply_to_target", target=top,
                 operation=dict(kind="extrude", offset=[0, 0, .5]), output_prefix="raised")
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([dict(command="operation", operation=box, output_prefix="body")])
    with client.prepare([raise_top]) as preview:
        report = review_preview(client, preview, out, max_silhouette_change=.10,
                                materials={"0": dict(base_color=[.24, .42, .64],
                                                     metallic=.35, roughness=.5)})
        print(out / "review.png", report["silhouette_accepted"])

# Compare retained snapshots without a running session.
replay = review_views(out / "before.html", out / "after.html", root / "replay",
                      max_silhouette_change=.10)
assert replay == report
```

## Read the results

Both functions require a fresh output directory. `review.png` pairs the material
and topology views. The last column shows common coverage in navy, additions in
teal and removals in orange. Inspect individual tiles such as
`front-after-topology.png`, `right-before-material.png`, `top-after-silhouette.png`
and `three-quarter-change.png`. White mask pixels represent occupied samples.
`report.json` contains the returned dictionary, including each HTML file's SHA-256,
document and revision, plus camera settings and added, removed and union pixel
counts per view.

The front camera looks from −Y, right from +X and top from +Z. The three-quarter
camera looks from the direction (4, −6, 4). Each orthographic pair fits both
meshes in their original world coordinates with 12% extra span. Translation and
scale changes therefore remain visible. The renderer takes one sample per pixel
center. Set `size` to an integer from 160 through 768 (default 320) for square
tiles. Keep it fixed across comparisons.

For each view, `change = (added_pixels + removed_pixels) / union_pixels`.
`silhouette_accepted` is true when `worst_silhouette_change` is at most the
required `max_silhouette_change` fraction in [0, 1]. Compare nonempty models
with visible coverage in all four views. An empty mask, including an edge-on
sheet, raises an error. Each viewer is limited to 64 MiB and 100,000 triangles.
A failed run can leave partial files. Use a new directory for the next attempt.

The metric only tests sampled silhouettes. Subpixel details and interior edits
can escape detection. Visible logical edges use a screen-space overlay.
Shading approximates base color, metallic and roughness under fixed lighting.
It omits preview annotations and textures (`textures_omitted` in the source
record). Open the [interactive HTML](../../docs/agent-guide.md#inspect-a-rendered-material)
to inspect textures and UVs. Continue to use Rust goals and
[geometry checks](../../docs/rust-geometry-checks.md) for production acceptance.
