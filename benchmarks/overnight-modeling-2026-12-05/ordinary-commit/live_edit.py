"""Run the archived hatch width edit and compare the current writer's checkpoint before/after preview."""
import argparse
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path.cwd() / 'scripts'))
import benchmark_live_shape_edit as benchmark
from benchmark_deep_runtime import Comparison

class CurrentWriterComparison(Comparison):
    def load(self, index, checkpoint, revision, key):
        value = super().load(index, checkpoint, revision, key)
        if key == "initial:load" and (self.out / f"initial-current-{index}.native.json").exists() is False:
            # Both readers migrate the same frozen input. Pin and compare their full emitted bytes.
            super().checkpoint(index, "initial-current")
        return value

    def checkpoint(self, index, key, original=None, source_documents=None):
        if key == "preview-private":
            original = self.native["initial-current"]
        return super().checkpoint(index,key,original,source_documents)

check_applied = benchmark.check_applied
def check_migrated_apply(comparison,index,revision,payload,out,before):
    payload = json.loads(comparison.native["initial-current"])["payload"]
    return check_applied(comparison,index,revision,payload,out,before)

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("baseline","candidate","fixture","out"):
        parser.add_argument("--"+name,required=True,type=Path)
    args = parser.parse_args()
    benchmark.Comparison = CurrentWriterComparison
    benchmark.check_applied = check_migrated_apply
    with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
        try:
            benchmark.run([args.baseline.resolve(), args.candidate.resolve()],args.fixture,Path(work))
        finally:
            summary = Path(work)/"summary.json"
            if summary.exists():
                args.out.write_bytes(summary.read_bytes())
