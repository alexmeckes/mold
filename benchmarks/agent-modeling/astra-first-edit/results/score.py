"""Aggregate the six paired packs without treating their meshes as independent timing samples."""
from collections import Counter
from pathlib import Path
from statistics import median
import json
import sys


def summarize(folder):
    groups = []
    totals = {key: Counter() for key in "abc"}
    for n in range(1, 7):
        pack = {}
        for key, stages in json.loads((folder/f"pack-{n}.json").read_text()).items():
            stats = Counter()
            for stage, row in stages.items():
                stats[stage] = row["charged_seconds"]
                stats["total"] += row["charged_seconds"]
                stats["elapsed"] += row["seconds"]
                stats[stage+"_passed"] = sum(c["passed"] for c in row["cases"].values())
                stats[stage+"_execution"] = row["execution"]
                stats[stage+"_tokens"] = row["python_source_tokens"]
                for field in ("attempts", "retries", "failed_runs", "execution", "python_source_tokens"):
                    stats[field] += row[field]
            pack[key] = stats
            totals[key].update(stats)
        groups.append(pack)
    pairs = {a+"_over_"+b: {stage: median(g[a][stage]/g[b][stage] for g in groups)
                           for stage in ("first","second","total")}
             for a,b in (("b","a"), ("a","c"), ("b","c"))}
    return dict(arms=dict(a="archived SDK", b="current SDK", c="Blender"), groups=groups,
                totals=totals, median_paired_ratios=pairs, model_tokens=None, all_tool_calls=None)


if __name__ == "__main__":
    print(json.dumps(summarize(Path(sys.argv[1])), indent=2))
