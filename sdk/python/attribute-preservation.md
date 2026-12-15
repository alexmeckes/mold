# Explicit attribute preservation guard

`assess_attribute_preservation(client, reference, *, expected_revision,
candidate=None, options=None, token=None)` performs one revision-guarded read-only
[`inspect_attribute_preservation`](../../docs/attribute-preservation.md) call.
`require_attribute_preservation` has the same arguments and raises `ValueError`
on a failed audit; `error.assessment` retains the full assessment.
Kernel rejections and transport errors propagate without retries.

```python
from mesh import require_attribute_preservation

reference = client.call({"command": "get_mesh"})["mesh"]
base_revision = client.revision
# commands is the explicit ordinary edit batch chosen by the caller.
with client.prepare(commands) as prepared:
    assessment = require_attribute_preservation(
        client, reference, expected_revision=base_revision,
        token=prepared.token, options={"hotspot_limit": 16},
    )
    prepared.commit()  # Publish this exact checked token at its guarded revision.
```


Supply a nonempty ordinary PolyMesh dictionary with numeric vertex-ID
correspondence to the candidate. `token` selects the exact retained prepared mesh
and is mutually exclusive with `candidate`; it must be a nonempty string. Both
the ordinary revision and the prepared token's base revision must match
`expected_revision`. Unknown, stale or consumed tokens reject. The returned
`token` must match the requested token. With neither candidate nor token the
current document is inspected. An explicit candidate inspects that immutable
mesh while still guarding the ordinary revision. A successful assessment does
not commit geometry, update client revision, or recover a failed live edit.

Results contain `passed` (bool), `status` (`pass`/`fail`), native `scope`, copied
`reference`, optional copied `candidate`, `candidate_scope` (`prepared`, `provided` or
`current_document`), optional echoed `token`, resolved `options`, `expected_revision` and the complete
copied native `inspection`. Inputs and returned evidence share no mutable objects.
The SDK rejects malformed, empty or contradictory native evidence, mismatched
revisions/options/scopes, and inconsistent failure counts or bounded witnesses.
A rejection never becomes a pass. A legitimate nonempty mesh can have no protected
features; the native global channel/label checks still apply.

`expected_revision` must be a Python u64 integer, excluding bool. The sole option
is integer `hotspot_limit`, 1–64, default 16. Mesh inputs must be finite JSON
values with string keys and fit the existing bounded traversal and 1 MiB request
budget. No coordinate rounding or numeric-ID remapping occurs. Optional channels
may be absent. Passing certifies only the exact protected-feature comparisons in
the native report, not visual appearance or geometric fidelity. Combine it with
an explicit [mesh quality policy](mesh-quality.md) and asset-specific acceptance.
