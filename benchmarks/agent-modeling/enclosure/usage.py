"""Summarize contestant costs without retaining conversation text or prompts."""
import argparse
import json
from datetime import datetime
from pathlib import Path


def summarize(path):
    turns = {}
    active = None
    pending = {}
    for line in path.read_text().splitlines():
        row = json.loads(line)
        kind, data = row['type'], row['payload']
        timestamp = datetime.fromisoformat(row['timestamp'].replace('Z', '+00:00')).timestamp()
        event = data.get('type')
        if kind == 'event_msg' and event == 'task_started':
            active = data['turn_id']
            turns[active] = {'started_utc': row['timestamp'], 'tool_calls': 0, 'waits': []}
        elif active and kind == 'turn_context':
            turns[active].update(model=data.get('model'), reasoning=data.get('effort'))
        elif active and kind == 'response_item' and event in ('custom_tool_call', 'function_call'):
            pending[data['call_id']] = (active, timestamp)
            turns[active]['tool_calls'] += 1
        elif kind == 'response_item' and event in ('custom_tool_call_output', 'function_call_output'):
            start = pending.pop(data.get('call_id'), None)
            if start:
                turns[start[0]]['waits'].append((start[1], timestamp))
        elif kind == 'token_usage_record' and data['turn_id'] in turns:
            turns[data['turn_id']]['tokens'] = data['turn_token_usage']
        elif kind == 'event_msg' and event == 'task_complete' and data['turn_id'] in turns:
            turns[data['turn_id']].update(submitted_utc=row['timestamp'], elapsed_seconds=data['duration_ms']/1000)
    for turn in turns.values():
        previous_end = 0
        seconds = 0
        for start, end in sorted(turn.pop('waits')):
            seconds += max(0, end - max(previous_end, start))
            previous_end = max(previous_end, end)
        turn['tool_wait_seconds'] = round(seconds, 3)
    return list(turns.values())


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('rollout', type=Path)
    args = p.parse_args()
    print(json.dumps(summarize(args.rollout), indent=2))
