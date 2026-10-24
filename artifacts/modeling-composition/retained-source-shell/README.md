# Detail-first shell on the previous receiver

This focused CPU reference probe uses the retained 498-quad detailed sheet from
`artifacts/curved-profile-sections/reference/flat_cage/mesh.json.gz`. The old averaged-normal
quad shell rejects at its existing feature-relative f32 bound. Authored-direction
shelling at the same paired thickness 0.0625 along +Z validates a closed body with
498 front + 498 back + 68 rim = 1,064 quads, leaving the source unchanged.

The preserved [probe source](probe.rs) was temporarily compiled as
`crates/mesh-model/tests/local_directional_shell_probe.rs`; it is not an installed
integration test. [summary.json](summary.json) records that invocation and the
separate 16 passing shell regressions. The source diagnostic is retained compressed.
This probe was CPU-only; GPU coverage belongs to the separate checked-in directional
shell tests and combined workflow. Directional thickness does not equal local normal
thickness, and no old tolerance or failure policy was changed.
