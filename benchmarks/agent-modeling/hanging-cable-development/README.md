
## One design path and a lower-resolution jacket

The editable game cable keeps its 257-station design path within a 5 µm
chord-length deficit. A derived 35-station path drives the jacket and retains
the original first and last chords. The largest measured centerline deviation
was 0.489 mm against a 1 mm limit, including f32 publication. Lifting one mount
regenerated the mesh. Both CPU reference and wgpu produced identical geometry
and reopened the native part and assembly.

A direct sweep in world coordinates rejected because an outlet corner could
not meet the profile-relative f32 limit. The accepted assembly keeps the jacket
in part-local coordinates and applies a rigid 1 m translation. Both original
world mount centers passed the 0.3 µm limit. The reports include the direct
world-coordinate rejection and its nearest-f32 witness.
[Measurements](dense-design-path.json) · [Workflow driver](../../../scripts/review_dense_cable.py)
