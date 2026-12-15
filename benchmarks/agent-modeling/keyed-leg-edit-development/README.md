# Native re-edit of a keyed furniture leg

Both agents moved the leg tip 0.4 m sideways and retained the original mounting
ring. Independent native reopen and export checks passed for both submissions.
Each author changed one value in the same editable source. All 150 vertices
and 146 faces satisfied the frozen physical shape, topology and finish checks.
The maximum corner error was 0.000000116 m against a 0.000002 m limit.

| Interface | Supervisor-observed completion | All artifacts ready | API requests | Response bytes |
| --- | ---: | ---: | ---: | ---: |
| Earlier Rust CLI | 128.00 s | 119.06 s | 16 | 4,357,053 |
| Updated Rust CLI | 109.50 s | 102.21 s | 18 | 3,636,696 |

Both arms used the full edit receipt and fetched the full schema. The updated
arm also encountered two rejected lookups. The 18.51-second difference measures
one pair of authors and does not isolate an effect of compact receipts.

The original grading script subtracted monotonic timestamps from separate
processes. It reported −0.0026 s and 0.0055 s, inconsistent with the saved
artifact times. Final adjudication uses the Unix timestamps captured by the
supervisor immediately before dispatch and after each final handoff. All five
required artifacts were ready before handoff on both arms. The archive
preserves the original timing records alongside the independently checked
native submissions, scripts, traces and geometry.

[Adjudicated run](paired-edit.json) · [Author evidence](author-evidence.tar.gz) ·
[Reference and wgpu workflow](physical-workflow.json) ·
[Editable fixture](../../../docs/examples/keyed-furniture-leg.json)

## Texture placement during a bend

The default map follows distance along the leg. At the same sampling ring,
bending the leg changed the longitudinal texture coordinate by up to 0.018515
UV units. With `side_v_policy: "station_index"`, all 576 sidewall corner slots
kept their longitudinal coordinates through the bend and width edits. Both caps
and the cross-section U coordinates matched the default at every state. The
reference and wgpu runs produced identical meshes and survived native reopen.
[UV measurements](station-anchored-uv.json) · [Reproduction driver](../../../scripts/review_keyed_sweep_uv.py)

## Recovering a parameter edit

The updated author guessed `set_program` and `update_program_parameters`.
The first lookup already pointed to the editable-program guide. Both rejected
names now return that read-only guide, which supplies executable compact
descriptions of `define_program` and `set_parameters`. Replaying the original
edit on the saved leg changed the bend to 1 and advanced revision 1 to 2.
The author had already downloaded the full schema before these lookups.
[Exact request replay](command-recovery.json)

## Triangle budget under a displacement limit

With a 0.04 m limit on original vertex displacement, 95 source vertices each
need their own surviving representative. Independent exact arithmetic checked
all 4,465 pairs. The closest pair has an axis gap of 0.0802804 m. Since the
surface is a connected, closed triangulated sphere, 95 surviving vertices
require at least 186 triangles. The requested 156 is impossible under
this QEM policy. A target of 186 remains unresolved by this check.

The original protected-edge check gave a floor of 66. Actual reduction retained
all 296 triangles. An independently authored 152-triangle leg kept the mounting
ring and passed the sampled distance and normal checks, but violated the
original-vertex displacement and UV stretch limits.

On the separate rock fixture at its documented 0.5 displacement limit, QEM
reached 76, 60 and 40 triangles. The post-generation normal check failed at 60,
and both the distance and normal checks failed at 40. Enabling the optional
inspection preserved the old reduction and assessment outputs for both assets.
[Verified floor and rock control](lod-displacement-floor.json) ·
[Reduction and alternate construction](lod-reduction-controls.json) ·
[Request and proof scope](../../../docs/lod-diagnostics.md)

## Independent agent feasibility decisions

Two Sol 6.1 agents received the same native leg, quality policy and five-minute
brief. Both proved the 156-triangle target impossible. Each supplied 100 source
vertices whose pairwise distances exceed 0.08 m, establishing a 196-triangle
lower bound. All 4,950 pairs in each submission passed independent verification.

| Rust interface | Supervisor handoff | Evidence ready | Requests | Rejections |
| --- | ---: | ---: | ---: | ---: |
| Earlier | 202.83 s | 189.40 s | 23 | 8 |
| With displacement preflight | 121.60 s | 102.86 s | 8 | 1 |

The earlier inspector returned a floor of 66. The updated inspector returned
186, sufficient to decide the brief before the author derived the stronger
Euclidean bound. Both agents fetched the full schema after guessing a reduction
operation name. This single development pair differs in author and CLI version.
[Adjudication](lod-agent-decisions.json) · [Submitted proofs and traces](lod-agent-evidence.tar.gz)

The eight distinct rejected lookups from these agents now lead to bounded
read-only discovery. Seven identify the mesh-reduction task directly.
For `simplify`, the response offers both mesh reduction and sampled-path
simplification. Following the canonical requests reproduced the 186-triangle
leg floor and an actual 76-triangle rock. [Exact lookups](lod-command-discovery.json)

### Compact command discovery

Seven paired runs of the same twelve command descriptions measured a median of
119.48 ms for the first sequence before caching and 23.04 ms after caching.
A fresh process took 13.21 ms and 13.06 ms for its first lookup respectively.
After both scopes had been queried, the median lookup fell from 9.60 ms to
0.0096 ms. The 312 compatibility probes compared exact response bytes,
including errors in each session mode. Process RSS growth was about 27 MiB
in both releases. These timings cover JSONL command discovery in a running
reference CLI. [Requests, raw samples and response hashes](compact-command-timings.json)
