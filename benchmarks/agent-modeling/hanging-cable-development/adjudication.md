The original `grades.json` is preserved unchanged. Its two failures came from grader assumptions absent from the original brief: resolving a relative save path against the grader's repository cwd, and requiring exactly one successful save/publication across all independent sessions.

The corrected `grade.py` resolves relative saves in the declared worker cwd, attributes the final artifact to the last acknowledged save, and independently reopens and measures that artifact even when protocol checks fail. `adjudicated-grades.json` separates numerical, prospective, protocol and editable-artifact checks and retains every request/error/byte count, session and successful save attempt.

| Worker | Final artifact / prospective proof | Seconds | Requests | Errors | Response bytes | Sessions | Saves |
|---|---|---:|---:|---:|---:|---:|---:|
| `game-cable-worker-jjcwnglv` | pass / pass for final attempt | 74.153838809 | 16 | 3 | 8,458,786 | 5 | 2 |
| `game-cable-worker-rdpoens_` | pass / pass | 65.949739159 | 7 | 0 | 2,537,321 | 3 | 1 |

The first worker's earlier private candidate also passes the numerical oracle, but the surviving verification file postdates that earlier commit. Its earlier pre-publication verification is **not established by the preserved evidence**. No overwritten verification file is inferred. The final attempt has matching preserved private measurements written before its commit, and the saved native file's modification time falls within the final save interval.

The second worker's relative `result.native.json` save was acknowledged successfully; the actual file is in its declared worker cwd and its modification time falls within that save interval. Its preserved measurements precede its single commit.

Both final meshes meet the unchanged numerical limits. Centerline chord lengths are 2.7998986740561564 and 2.799901772673891; conservative shape-distance bounds are 0.0003183046727234525 and 0.00030852946755149604, respectively. Both native sources reopen at revision 1 and remain editable. These are one-pair development observations, not formal timing claims.

`adjudication-inputs.json` records the input hashes, sizes and modification timestamps. `adjudication-preservation.json` confirms all author files and original grades remained unchanged. The original grader is retained as `grade.original.py`; authors were not rerun.
