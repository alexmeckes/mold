# Verified native revision timings

The updated batch helper took **55.7% less time on the CPU reference executor**
and **53.9% less time on Metal** than the [frozen batch SDK](../astra-first-edit/results/README.md)
at the paired median. Every file still had an independent native reopen.
This replay measures the execution of `mesh.edit_files`. It excludes the
agent's discovery and coding time.

## Six four-part packs, two rounds

Each measurement sums two consecutive four-file revisions in milliseconds.
The second edit reopens the first outputs. Medians are over 12 measurements
per arm on a shared Mac. Percentage reductions are the medians of paired
within-pack reductions, calculated from unrounded times.

| Executor | Frozen SDK | Updated with full catalog | Updated with compact reply | Reduction vs frozen | Reduction vs full |
| --- | ---: | ---: | ---: | ---: | ---: |
| [CPU reference](results/reference.json) | 1,373.5 | 1,252.6 | 611.6 | 55.7% | 54.7% |
| [Apple M5 Pro, Metal](results/metal.json) | 2,306.5 | 1,758.7 | 1,072.0 | 53.9% | 41.3% |

The compact path finished earlier in all 12 comparisons against each other
configuration on each executor. The two passes use the same packs. These are
repeated measurements of small assets. Metal runs GPU recipe construction
with CPU planning and validation. Absolute times vary with host load.

## What changed

The frozen SDK launched a new writer and verifier per file. Both updated
configurations reused one writer per batch, loaded bounded private snapshots,
and still launched a new verifier per file. The middle configuration asked
for the full catalog everywhere. The last configuration asked each executor
for `{"command":"capabilities","detail":"compact"}`. The ordinary reference
response used 445 bytes including the JSONL envelope and newline, compared
with 692,591 for the complete catalog. The full and compact responses agreed
on the backend, adapter and full-history save policy. The supplied binary
was identical across all arms.

The [replay driver](replay.py) verified the starting files and the frozen
SDK against [the trial manifest](../astra-first-edit/results/freeze.json).
It issued the same control changes, count-checked terrain selection and
saved-group reuse in every arm. It ran all six execution orders, then
reversed them for a second pass. The clock includes kernel launches,
checkpoint I/O, verification and publication. It excludes Python startup,
imports, input preparation and the additional equality checks.

Within each executor, the driver required equal retained content, before
and after states and commands in history, revision, document identity,
request counts, program digests and verification reports. Request UUIDs
vary across runs. The [independent replay](check_geometry.py) then ran
the first edits on CPU and the second on Metal, and repeated in reverse.
The [48 paired results](results/geometry.json) matched in whole mesh,
retained program and OBJ hashes across orders. Every whole mesh also
matched the corresponding graded batch submission. The replay uses a
saved terrain group in every pack, so it compares the geometry of the
original submissions separately from the new program controls.

## Run on a new build

Use the pinned toolchain from the repository root. The recorded CLI was
built with release LTO off. Run the measurements sequentially. The GPU run
and cross-executor check require a working GPU adapter.

```sh
set -eu
mkdir -p artifacts/local
d=$(mktemp -d "$PWD/artifacts/local/verified-edits.XXXXXXXX")
b=benchmarks/agent-modeling/edit-verification
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli --target-dir "$d/target"
cli="$d/target/release/mesh-cli"
python3 -B "$b/replay.py" --binary "$cli" --out "$d/reference"
python3 -B "$b/replay.py" --binary "$cli" --gpu --out "$d/gpu"
python3 -B "$b/check_geometry.py" --binary "$cli" --out "$d/geometry"
```

The drivers require fresh output paths. Each removes its temporary copies
and retains a single JSON report. See the [author trial](../astra-first-edit/results/README.md)
for the separate comparison with Blender, which used the earlier verifier.
The updated SDK used for these timings is in the [follow-up archive](../astra-verified-edits/results/submissions.tar.xz).
The [compact control view](../astra-verified-edits/results/README.md#inspection-after-the-trial)
was added later. The geometry report reproduced byte for byte after that change.
