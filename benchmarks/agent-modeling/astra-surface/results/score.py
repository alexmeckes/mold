"""Summarize verified group reports and stage clocks. Use a fresh destination."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median

TOOLS = {'current':('red','kernel'), 'archived':('blue','kernel'), 'blender':('red','blender')}


def summarize(root, graded):
    packs = []
    totals = {tool:Counter() for tool in TOOLS}
    for group in range(1,5):
        pack = {}
        for tool,(color,arm) in TOOLS.items():
            record = json.loads((graded/f'{color}-{group}/score.json').read_text())[arm]
            log = (root/color/str(group)/arm/'events.jsonl').read_text()
            events = [json.loads(line) for line in log.splitlines()]
            stats = Counter()
            for stage, row in record.items():
                clock = [e for e in events if e['stage']==stage and e['event'] in ('attempt','exit')]
                assert [e['event'] for e in clock] == ['attempt','exit']*row['attempts']
                stats[stage+'_execution'] = sum((b['time_ns']-a['time_ns'])/1e9
                                               for a,b in zip(clock[::2],clock[1::2]))
                stats[stage+'_passed'] = sum(c['passed'] for c in row['cases'].values())
                stats[stage+'_charged'] = row['charged_seconds']
                stats[stage] = row['seconds']
                for k in ('attempts','retries','failed_runs','script_bytes','python_source_tokens'):
                    stats[k] += row[k]
            for suffix in ('','_execution','_charged'):
                stats['total'+suffix] = stats['build'+suffix] + stats['edit'+suffix]
            totals[tool].update(stats)
            pack[tool] = stats
        packs.append(pack)
    ratios = {other:{stage:median(pack['current'][stage]/pack[other][stage] for pack in packs)
                     for stage in ('build_charged','edit_charged','total_charged')}
              for other in ('archived','blender')}
    return dict(packs=packs,totals=totals,median_paired_current_over_other=ratios,
                model_tokens=None,all_tool_calls=None)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('run', type=Path)
    parser.add_argument('graded', type=Path)
    args = parser.parse_args()
    print(json.dumps(summarize(args.run,args.graded), indent=2))
