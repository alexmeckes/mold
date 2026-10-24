import copy
import json
from pathlib import Path
import subprocess
import sys

base = json.loads(Path('docs/examples/bevel-quad-route.jsonl').read_text().splitlines()[1])
cases = [
    ('empty_profile', {'profile': []}),
    ('even_profile', {'profile': [[1, 0], [0, 1]]}),
    ('oversized_profile', {'profile': [[1, 0]] * 19}),
    ('nonprogressing_profile', {'profile': [[1, 0], [0.8, 0.1], [0.9, 0.2], [0.1, 0.8], [0, 1]]}),
    ('boundary_profile_sample', {'profile': [[1, 0], [0.8, 0.2], [0.4, 0.4], [0.2, 0.6], [0, 1]]}),
    ('negative_width', {'width': {'kind': 'constant', 'width': -0.1}}),
    ('wide_rail', {'width': {'kind': 'constant', 'width': 1}}),
    ('missing_start', {'start': None}),
    ('missing_end', {'end': None}),
    ('zero_transition', {'start': {'length': 0, 'poles': [2]}}),
    ('overlapping_transitions', {'start': {'length': 13, 'poles': [2]}}),
    ('missing_pole', {'start': {'length': 4, 'poles': []}}),
    ('pole_outside_transition', {'start': {'length': 4, 'poles': [4]}}),
    ('unsampled_pole', {'start': {'length': 4, 'poles': [2.125]}}),
    ('oversized_supports', {'corner_support': [0.1] * 9}),
    ('unordered_supports', {'corner_support': [0.5, 0.25]}),
    ('support_on_straight_route', {'corner_support': [0.5]}),
    ('invalid_bias', {'corner_bias': 0.75}),
    ('bias_on_straight_route', {'corner_bias': 0.25}),
    ('offset_on_straight_route', {'pole_offset': 1}),
    ('bias_before_width', {'corner_bias': 0.75, 'width': {'kind': 'constant', 'width': -0.1}}),
    ('profile_before_bias', {'profile': [], 'corner_bias': 0.75}),
]
requests = []
for name, edits in cases:
    request = copy.deepcopy(base)
    request['request_id'] = name
    request['commands'][0]['program']['steps'][1]['action']['operation']['params'].update(edits)
    requests.append(request)
process = subprocess.run([str(Path(sys.argv[1]).resolve()), 'run', '--reference'],
                         input=''.join(json.dumps(r) + '\n' for r in requests),
                         capture_output=True, text=True, check=True)
responses = [json.loads(line) for line in process.stdout.splitlines()]
assert len(responses) == len(cases)
for (name, _), response in zip(cases, responses):
    assert not response['ok'], (name, response)
    assert response['revision'] == 0, (name, response)
result = {name: response for (name, _), response in zip(cases, responses)}
output = Path(sys.argv[2])
with output.open('x') as stream:
    stream.write(json.dumps(result, indent=2) + '\n')
print(f'{len(cases)} rejected cases, all at unchanged revision zero')
