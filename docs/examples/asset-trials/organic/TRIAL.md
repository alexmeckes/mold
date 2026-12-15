# Creature head trial record

CPU reference execution used the pre-existing release CLI, SHA-256
`3357242996e3c23830e4626fed743c9f2aa375cdc688a07c21c2cfcd483cd205`.
No builds, engine edits, GPU checks or performance measurements were run.

The fixed brief is a head 2 units wide, 2 units tall and initially 1.4 units deep,
with a short forward muzzle and raised eyes at `[-.44,-.68,1.4]` and
`[.44,-.68,1.4]`. Eye radii are `[.22,.16,.22]`, with the same five authored
sections in every eye attempt. Each fresh run writes `brief.json` before requests.

Successful composition: sixteen-sample closed head loft, a symmetric replayable
grab stroke with protected end rings, one volume-preserving relaxation, and a
separate staged eye loft consumed by two assembly instances. The original head
has 128 vertices and 114 faces. Staged sources have 208 vertices and 180 faces;
the assembly has three instances, reusing its 66-face eye source twice.

Independent checks measured forward muzzle silhouette displacement
`0.17500001192092896`, 32 exactly fixed end-ring vertices, exact reflected vertex
symmetry after relaxation, and relative enclosed-volume error
`1.916998377531898e-09`. The head checkpoint reopens to an identical mesh; the
assembly checkpoint reopens to identical source geometry and resolved assembly.
The binary hash was unchanged after execution.

All attempts remain under ignored `artifacts/local/`:

| Directory suffix after `asset-trial-organic-20261031-` | Outcome |
| --- | --- |
| `a` | Three head stages accepted; original eye placement rejected for geometric intersection. Driver stopped on an overly strict exact decimal-versus-f32 bounds comparison. |
| `b` | Same geometry outcome; driver stopped because a cross-regeneration displacement check incorrectly reused entity IDs. |
| `c` | Head-only partial exported to OBJ, GLB and HTML and reopened exactly. Verification compares geometric landmarks and expected f32 source bounds. |
| `d` | Same partial exported/reopened. Assembly eye staging at x=4 rejected: `loft frame evaluation exceeds section-relative error bound 2e-6`. |
| `e` | Final assembly alternative exported and reopened. Eye staging below the head at pivot `[0,0,-.5]` satisfies the unchanged constructor guards. Rigid instance centers remain the exact authored brief values, converted by the ordinary f32 API. Discovery reused from `d` after checking the binary hash. |

Final evidence is `artifacts/local/asset-trial-organic-20261031-e/report.json`,
with full protocol, stage programs, schemas, meshes and rejected-edit diagnostics
alongside it. `creature-head.*` retains the accepted head-only partial.
`creature-assembled.glb` and `creature-assembled.html` contain the complete visual
assembly. `assembly-source.native.json` and `creature.assembly.json` retain the
editable sources and separate assembly manifest.

The same-mesh eye rejection remains unresolved: assembly overlap is explicit and
does not establish a welded head, Boolean union, subdivision-ready facial topology
or complete character production quality. Rejections were not converted into
passes by changing dimensions, rounding targets, or weakening kernel guards.
