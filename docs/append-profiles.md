# Appending profiles to an existing document

`AppendProfile { profile }` / JSONL `append_profile` constructs a new isolated
XY z=0 profile alongside existing components. It preserves every existing ID,
face chart, optional UV1/color channel, material, shading and edge seam/crease
policy. The new profile receives fresh IDs from the document's monotonic
allocator. Its `faces` role contains only the new profile face, suitable for a
later `profile_offset_miter`, `panel_seat` or other compatible profile operation.
New vertices also appear in `vertices.created` and new boundary edges in
`edges.boundary`.

```json
{"kind":"append_profile","parameters":{"profile":{"outer":{"kind":"rectangle","center":[4,0],"size":[2,2]},"holes":[{"name":"bore","shape":{"kind":"rectangle","center":[4,0],"size":[0.5,0.5]}}]}}}
```

The constructor supports the ordinary profile shapes and up to 16 named holes,
with existing per-loop (3..64 corners), total-face (1024 corners), winding,
containment and precision checks. Source and output are bounded to 8192 vertices
and 8192 faces. The profile is built and validated independently before combining
it with a clone of the source. Full-document exact represented-triangle
intersection validation rejects contact, crossing and coplanar overlap before
publication. It performs no implicit weld, union, solid containment test or
placement search; a profile enclosed entirely inside a closed solid can be
disjoint from its represented surface.

Raw operations and construction programs expose the constructor. There is no
selection edit form because creation needs no existing target. Program action
`{"kind":"append_profile","outer":...,"holes":[...]}` uses exactly the same
bounded scalar profile-shape expressions as `profile`. Native documents require
`profile_append_v1` in current programs, history and retained request receipts;
clean older documents upgrade. Failed program replay preserves published content,
revision, history and receipts while retaining provisional ID reservations under
the standard allocator contract.

The older `Primitive::Profile` / program `profile` constructor keeps its empty
mesh requirement. Explicit append is necessary when additional sketches are added
to an enclosure. CPU code plans and validates topology; the configured GPU
executor constructs new vertices from literal recipes and copies existing
positions. Optimization remains paused.

[`program.json`](../artifacts/append-profile/program.json) builds a box, appends
a named-holed profile and offsets only the appended face. The `x` parameter moves
the new profile; setting `x` to 0.75 intersects the box and rejects atomically.
