# Profile junction cores and whole joining rows

Two bounded modeling primitives now work through Rust operations, named selections,
Scalar programs and JSONL discovery:

- `profile_junction_patch` redistributes a ten-valence junction center to valence
  five inside a selected quad disk, retaining its boundary and incoming spans.
- `boundary_row_control` authors complete first-interior rows using directions
  and physical boundary-to-control spacing.

The fixture composes existing constrained subdivision fairing before the guided
core replacement and three row edits. No second fairing solver was introduced.
Sol 6.1 agents implemented the geometry and workflow; root reviewed integration,
ran the workspace gate, independently checked published results and inspected the
Metal viewer. The [feature guide](../../docs/full-profile-junctions.md) states the
exact contracts. Optimization remains paused.

## Supported scope and preserved geometry

The composed source region is **230 faces**, covering floor, floor collars, walls,
shoulder collars and shoulder transitions. The topology operation selects a
**170-face context** and replaces only its **30-face core**. That context alone
does not contain the outer shoulder-transition band. The three row disks contain
33, 32 and 31 faces and supply all 45 physical station controls.

The junction center changes from valence ten to five. The core's 15 interior
vertices have seven valence-three, two valence-four and six valence-five vertices.
This is a bounded template and authored placement, not general quad remeshing.
The thin fixture needs explicit representable position guides; unsupported
automatic placement still rejects at the existing precision guard.

All 45 incoming-section vertices and their edge fields remain exact. Frozen
source frames distinguish full shoulder-to-shoulder width, wall-to-wall width and
depth. Outside the 230-face union, **793 faces, 898 vertices and 1,690 edges** retain
their indexed geometry and fields exactly. Source dimensions and quality domains
are unchanged. [The workflow report](workflow/reference/report.json.gz) contains the
section, exterior and final physical-lock audits.

| Published stage | Vertices | Edges | Logical quads |
| --- | ---: | ---: | ---: |
| Cage | 1,068 | 2,090 | 1,023 |
| Directional shell | 2,136 | 4,268 | 2,134 |
| Subdivided shell | 8,538 | 17,072 | 8,536 |

Independent row audits find zero authored-target and spacing error across all
45 stations in each baseline/edited CPU/Metal cage. Independent shell audits
match every represented centered-offset vertex, with zero transverse motion and
maximum half-thickness rounding error `2.98e-8` model units. These are finite f32
geometry checks, not continuous surface guarantees.

## Fixed quality result and regressions

All original ten physical 17×17 grids remain unchanged: **2,890/2,890 samples**,
with no alignment, filtering or omitted samples. The acceptance gate requires at
least one percent lower junction normal RMS against both frozen targets.

| Junction target | Prior RMS | Default RMS | Edited RMS | Default / edited reduction |
| --- | ---: | ---: | ---: | ---: |
| Legacy represented cage | 12.894767° | 12.748782° | 12.748783° | 1.132129% / 1.132122% |
| Independent analytic target | 5.221310° | 5.006161° | 5.006162° | 4.120592% / 4.120569% |

**Quality remains mixed.** Junction normal-variation RMS increases from
1.319549 to 1.338411 radians per unit, and its maximum increases from 4.434289 to
4.741799. Legacy worst height error and both targets' mean absolute height and
mean normal errors also regress. Additional increases occur in the border
floor/walls, concave turn and zero-depth interior. The complete
[default measurements](workflow/reference/quality-baseline.json),
[edited measurements](workflow/reference/quality-changed.json) and
[all metric deltas](workflow/reference/report.json.gz) retain those regressions.

The existing fairing solver's separate [intermediate audit](checks/fair-stage/fairing-audit.json)
reports bending objective `0.0397844289 → 0.0201601667`, 43 iterations, position
error `0.000134738 ≤ 0.02` and maximum motion `0.249999992 ≤ 0.25`. It is an
explicit-reference prospective audit at the fairing stage. Its bending objective
is not claimed to transfer unchanged across later topology edits.

After face retirement, the final lock uses a frozen physical XY intersection on
the complete one-pass subdivision triangle surface. Height errors are
`0.000336765` and `0.000337277`, below `0.02`; missing or layered hits reject.
This does not preserve the retired face/sample address or prove a limit surface.
The shaded viewer instead shows the closed shell. [Visual review](review/README.md)
records remaining long/skewed quads, waviness and tight/pinched transitions.

## Native persistence and actual edit

The full construction reproduces the accepted cage and saves a **35,059,821-byte**
baseline checkpoint. Its real guide-coordinate edit changes geometry, but saving
that enlarged full history rejects at the unchanged **67,108,864-byte** limit.
The [actual rejection](checks/full-history-native-limit/native-limit-summary.json),
full baseline native, complete recipe and both resulting cages are retained.

The accepted workflow keeps the five finishing steps active over the exact frozen
upstream cage. Earlier history is retained in those checkpoints, but upstream
curvature/path parameters are not controls of the active finishing program.
Regenerating upstream geometry requires rebuilding that program's base from the
separately retained complete construction. No native format, serialization,
precision or resource limit was relaxed.

| Staged editable checkpoint | CPU reference bytes | Metal bytes |
| --- | ---: | ---: |
| Baseline | 52,604,143 | 52,604,783 |
| Edited guide | 63,614,485 | 63,615,685 |

The tested edit changes one guide Z coordinate by `1/1048576` model units, within
the narrow declared baseline ±`1/1048576` range. This does not demonstrate arbitrary
upstream shape edits or guarantee that further accumulated history fits. Preview
commit/discard, idempotent replay, exact undo/redo, native reopening and both
downstream derivations pass. An out-of-range edit rejects during parameter
validation, preserving revision and the complete native payload except permitted
allocator advancement. Focused operation tests separately cover geometric failures.

[Full-construction fidelity](checks/full-history-native-limit/staged-fidelity.json)
compares both staged cages with their complete-construction counterparts, including
topology and fields up to ID remapping. Unique vertex positions exclude ambiguous
coordinate matching for these cages.

## Tests, backends and exports

The root-run [workspace gate](checks/workspace-gate/summary.json) passes formatting,
strict all-target workspace Clippy, the release build, **1,805 Rust tests**, and
reference/actual Metal protocol smoke. There are zero failures and one pre-existing
ignored manual diagnostic. Rust 1.98.1, committed Cargo.lock and
`CARGO_PROFILE_RELEASE_LTO=off` were used. The final
[Python suite](checks/root-review/python-final.log) passes **90 tests**.

The [paired workflow](workflow/summary.json) uses explicit CPU reference and
Apple M5 Pro/Metal. GPU recipe construction includes CPU topology planning and
publication validation, without fallback. Root's independent
[literal readback](checks/root-review/literal-readback.json) proves exact complete
indexed mesh equality, including IDs, allocator and fields, for **eight pairs**;
all eight GLB pairs are byte-identical. The
[Khronos validation](checks/independent/final2-gltf-validation.json) reports
**zero errors and zero warnings in all 16 GLBs**. These checks establish bounded
correctness, not performance or a general GPU scaling advantage.

[Independent audits](checks/independent/final-summary.json) also cover all four row
cases, four shell cases and final CLI schemas/examples. The standalone row example
passes all eight requests. Geometry fixtures exercise nondefault fields and both
new operations on actual Metal. New native usage requires `full_profile_junctions_v1`.

The [final CLI manifest](checks/final-cli-manifest.json) records SHA-256
`912e266289bf29a3c1644970a19c7f2ad62ede5e75c8296440a6cda7e09d8324`.
The final driver gained additional report exports, portable proof paths and
stronger parity assertions after the paired run started; separate post-run audits
establish those claims. They do not change the executed modeling requests.
Use the maintained [driver](../../scripts/verify_full_profile_junctions.py) and
feature-guide command to reproduce into a fresh ignored output directory. The
compact public JSONL template requires exact source-reference enrichment by that
driver; it is not a directly runnable standalone request file.

## Retained evidence

[Readback](readback.json) verifies 177 archived source files losslessly, including
deterministically gzipped large JSON, plus six referenced immutable inputs.
The [manifest](manifest.json) records original and retained hashes and sizes:
1,494,525,637 original bytes and 119,888,657 retained source-file bytes. Existing
evidence remains untouched. No executable binaries are archived.

Copied source/guide snapshots and diagnostic scripts preserve their original
bytes and historical paths; the maintained repository guide and driver are the
portable entry points. The self-negative report intentionally rejects an unchanged
candidate. Exploratory order-feasibility reports are aggregate evidence only;
the authoritative complete accepted meshes and checkpoints are under `workflow/`.
