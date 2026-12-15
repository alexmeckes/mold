# Surface-attached repeated details

`surface_attach` copies complete vertex-connected source components onto a separate named face selection in the current document. It reprojects 1–16 explicit sample origins every regeneration; no contact coordinates are baked. Projection only queries the selected target triangles, never another document mesh. The selected target must triangulate to 1–2048 triangles. Coordinates, maximum distance, source anchor and normal offset use document model units.

The rigid frame maps `source_up` to the chosen oriented surface normal. `source_forward` is projected perpendicular to source up; `target_forward` is projected perpendicular to each contact normal. Zero or parallel axes reject. Choose `hit_triangle` for the intersected facet, `interpolated_smooth` for the crease-aware shading normal, or `logical_face` for the oriented area normal of the polygon, including its holes. `ambiguity` chooses `reject` or deterministic `canonical`. Triangle and normal provenance, barycentrics and ambiguity are reported.

Example program edit (the earlier step output `shell.faces` is the target; the edit target independently selects the complete fastener):

```json
{"kind":"surface_attach","target_selection":"shell.faces","params":{"samples":[[1,0,4],[2,0,4]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":8,"normal_offset":{"parameter":"clearance"},"anchor":[0,0,-0.1],"source_forward":[1,0,0],"source_up":[0,0,1],"target_forward":[1,0,0],"normal_policy":"hit_triangle","ambiguity":"canonical","keep_original":false}}
```

Selection edits use the same shape with numeric scalar values. Low-level `Operation::SurfaceAttach` takes explicit `faces`, `target_faces` and `SurfaceAttachParams`. Any missed ray or exceeded distance rejects the entire transaction. Target/source shared vertices and incomplete source components reject. Outputs are `faces`, `copies`, `instance_1` through `instance_N`. UV0/UV1, corner colors, material, shading, quad diagonals, seams and creases retain source identity and provenance.

Read-only JSONL command `inspect_surface_attachments` accepts `selection` (target name) and numeric `params`. Response `contacts.samples` contains actual triangle hits and normals; `anchors` contains each hit plus `normal_offset * normal`. `coordinate_space` is `document_model_units`. The Rust equivalent is `surface_attach::inspect_contacts`.

Copies remain disjoint topology. All existing exact geometric intersection validation remains active, including touching: a source underside seated with zero clearance can reject. Supply positive clearance and enough clearance for the curved surface under the entire source footprint. This operation does not deform the source, weld surfaces, avoid collisions or infer an attachment footprint. A finite normal offset can move the copy through other geometry and is still validated atomically. Native checkpoints require `surface_attachments_v1`, including operation data retained only in history or abandoned request receipts.

The shared repetition precision audit rejects transforms whose f32 error exceeds
`1e-5` times the shortest source edge. Small details authored far from the origin
can fail this bound; authoring a reusable detail near the model origin reduces
cancellation. This guard remains active for both backends.
