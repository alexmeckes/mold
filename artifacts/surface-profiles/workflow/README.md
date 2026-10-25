# Curved shoulder acceptance

The [summary](summary.json) records a passed CPU-reference and actual Apple M5 Pro
Metal run using the final frozen CLI. Seven complete mesh snapshots and seven GLB
snapshots match exactly between executors. The [retention manifest](retention.json)
records original and stored hashes; large JSON/JSONL files are losslessly gzipped.

Run from the workspace root after building the pinned CLI, using a new directory:

```sh
python3 scripts/verify_surface_profiles.py --mode both \
  --out artifacts/local/my-surface-profile-check
```

The 64-quad curved source becomes a 664-quad recessed border, a 909-quad cage with
a raised Y, a closed 1,850-quad shell and a 7,400-quad finite subdivision finish.
Both baseline and changed native cages reopen with independently checked parameter
maps and regenerate full finishes. CPU spatial queries find zero intersections in
both derived variants for both executors. The full native payload is unchanged
apart from the monotonic allocator watermark after the rejected angle-bound edit.
Preview/discard, replay, undo/redo and ID-independent regeneration also pass.

The fourteen GLBs pass [Khronos validation](../checks/workflow-gltf-validation.json)
with zero errors and zero warnings. The [Metal viewer](gpu/smooth/viewer.html)
shows the final derived mesh. Native checkpoints persist the cage and complete
recipe; saving full high-detail history is not part of this acceptance contract.
GPU execution retains CPU topology planning and publication validation.
