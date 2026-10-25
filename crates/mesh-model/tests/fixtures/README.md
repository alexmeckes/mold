# Profile junction fixture

`profile-junction.json` retains 217 faces from the curved-panel cage recorded at
`artifacts/surface-topology-transitions/workflow/reference/transitioned/model.mesh.json.gz`.
The source file's SHA-256 is
`1700b27a468f64843d0610577465f8256374bd7f8a9f4523f16ca627b71c4086`.

The 170-face selected disk and its exterior face collar retain source coordinates,
IDs, diagonals, corner fields, edge masks and allocator state. Unused mesh records
were removed. The fixture includes 15 explicit, exactly representable position
guides for a conditioned replacement of its 30-face junction core. These authored
guides are input data, not a claim that automatic placement succeeds on this cage.

Model tests check boundary and exterior preservation, fields, motion rejection,
the automatic precision rejection and finite subdivision. GPU tests use the same
fixture and additionally populate UV1 to compare complete CPU and Metal results.
The 217-face fixture does not replace the complete 1,023-face panel workflow or
its frozen physical quality targets.
