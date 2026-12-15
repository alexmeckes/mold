"""Recompute paired authoring ratios and totals from retained reports."""
from collections import Counter
import json
from pathlib import Path
from statistics import median
import sys


def score(folder):
    pairs = []
    totals = {k: Counter() for k in ("a", "c")}
    for n in range(1, 7):
        data = json.loads((folder / f"pack-{n}.json").read_text())
        pair = {}
        for arm in totals:
            stats = Counter()
            for stage, row in data[arm].items():
                stats[stage] = row["charged_seconds"]
                stats["total"] += row["charged_seconds"]
                stats["elapsed"] += row["seconds"]
                stats[stage + "_passed"] = sum(c["passed"] for c in row["cases"].values())
                stats[stage + "_execution"] = row["execution"]
                for key in ("execution", "attempts", "retries", "failed_runs", "python_source_tokens"):
                    stats[key] += row[key]
            pair[arm] = stats
            totals[arm].update(stats)
        pairs.append(pair)
    ratios = {k: median(p["a"][k] / p["c"][k] for p in pairs)
              for k in ("total", "first", "second")}
    return dict(arms=dict(a="verified SDK", c="Blender"), pairs=pairs, totals=totals,
                median_paired_a_over_c=ratios, model_tokens=None, all_tool_calls=None)


if __name__ == "__main__":
    print(json.dumps(score(Path(sys.argv[1])), indent=2))
