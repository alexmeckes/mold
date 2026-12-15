# Try an edit without publishing it

Use `mesh_advice` with an ordinary [Client](transport.md) and a direct-edit
document. Each candidate goes through Rust's `prepare` on the chosen executor.
The helper discards every successful candidate and returns its compact count
difference. A rejected candidate keeps the diagnostic and a suggested next
step. No helper commits an edit, bakes a program or changes your goals.

## Find surfaces that accept an inset and test a bevel

Run from the workspace root with `PYTHONPATH=sdk/python` and a built release CLI.

```python
from mesh_kernel import Client
from mesh_advice import assess_surfaces, probe_bevel


def face(direction):
    query = dict(kind="normal", direction=direction, min_dot=.999)
    return dict(source=dict(kind="query", query=query), entity_kind="face",
                min_count=1, max_count=1)


top, side = face([0, 0, 1]), face([1, 0, 0])
rims = [dict(source=dict(kind="edges", target=f), entity_kind="edge",
             min_count=4, max_count=4) for f in (top, side)]
edge = dict(source=dict(kind="intersection", targets=rims), entity_kind="edge",
            min_count=1, max_count=1)

with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([dict(command="operation", output_prefix="body",
                       operation=dict(kind="primitive",
                                      parameters=dict(kind="box", size=[2, 2, 1])))])
    source = client.identity()
    guard = dict(expected_document_id=source["document_id"],
                 expected_revision=source["revision"])
    surfaces = assess_surfaces(client, {"top": top, "side": side},
                               dict(kind="inset", distance=.6), **guard)
    assert surfaces["accepted_surfaces"] == ["top"]
    print(surfaces["trials"][1]["failure"])
    widths = probe_bevel(client, edge, [.5, .375, .125, .75], **guard)
    assert widths["largest_accepted_width"] == .375
    assert client.identity(refresh=True) == source
```

The top has room for the inset. The side produces a crossing or touching loop.
The bevel trial uses the original edge shared by the top and side. Each trial
starts from the **same published revision**. Trying these edits independently
does not establish that they compose.

- `assess_surfaces` accepts 1–32 labels mapped to count-checked face targets.
  Use `client.describe_operation(name)["schemas"]["selection_operation"]`
  for the edit shape. Each target is tested as a whole. Optional `goals=[...]`
  appends the same native `check_goals` to every trial in either helper.
- `probe_bevel` uses the ordinary single-edge `bevel` and 1–32 explicit positive
  widths. It tries every entry in order. Set `refine_steps=5` to test up to
  five additional midpoints between the largest success and the next larger
  rejection. The two bounds are `largest_accepted_width` and `next_rejected_width`.
  Without both outcomes there is no interval to refine. The total budget
  remains 32 trials, including refinement. The reported lower bound is the largest
  **tested input** accepted under the ordinary f32 width contract, or `None`.
  It gives no continuous maximum or monotonicity guarantee. Keep any authored
  design and quality limits in force.
- Use `explain_failure(error)` with a `KernelError` or failed JSONL response to
  inspect a rejection separately. Read the original diagnostic for nested
  steps, remedies and candidate witnesses. Never reuse unpublished IDs.

Use one client exclusively during a batch. Identity/revision mismatches,
intervening requests, transport problems, cleanup failures and unclassified
errors stop the batch. For a timeout, follow [transport recovery](transport.md)
before continuing. Discard any token returned by a recovered prepare. For a
chosen edit, prepare again at the checked revision and inspect the actual
candidate before committing. Active programs, precise sessions and assemblies
require their own editing APIs.

## Identify unexpected changes in saved revisions

For two saved ordinary programs, declare every expected changed path. For a
centered box with only its height parameter changed, the following example
expects the Z bounds, volume and area to change as well.

```python
from mesh_advice import review_changes

review = review_changes(
    before, after, binary="target/release/mesh-cli", reference=True,
    expected=[["program", "parameters", "height", "value"],
              ["mesh", "bounds", "max", 2], ["mesh", "bounds", "min", 2],
              ["mesh", "signed_volume"], ["mesh", "surface_area"]])
print(review["unexpected"], review["missing"], review["stale_targets"])
```

Paths start with `program`, `dimension_target` or `mesh`. A truncated domain or
omitted path makes `paths_match` false and appears in `incomplete_domains`.
Missing paths are reported only for complete domains. Increase `max_changes`
(default 32 per domain, maximum 4096) to inspect more changes. Review stale
drawing stamps independently even if the paths match. Read `comparison` for the
[original comparison](revision-compare.md), including old and new values.
Matching paths alone says nothing about intended values, common ancestry,
unreported fields or physical quality.

## Test alternative dimensions on a live program

Use `probe_parameters` for an ordinary editable program. Each labeled mapping
is one native `set_parameters` trial. Every candidate starts from the same
published document and revision. Supply the same final `goals` for every
alternative if your design requires them. The caller chooses which acceptable
change to prepare for publication.

```python
from mesh import model, probe_parameters
from mesh_kernel import Client

with Client("target/release/mesh-cli", reference=True) as client:
    part = (model.box(120, 80, 40).shell(3).fillet_vertical(8)
            .top.hole_grid(rows=2, columns=4, margin=12, diameter=6))
    part.apply(client)
    base = client.identity()
    options = {"wide_bores": {"diameter": 36}, "longer": {"width": 140}}
    report = probe_parameters(client, options, expected_document_id=base["document_id"],
                              expected_revision=base["revision"])
    assert [trial["accepted"] for trial in report["trials"]] == [False, True]
    assert client.identity(refresh=True) == base
```
