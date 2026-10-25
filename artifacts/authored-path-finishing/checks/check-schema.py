"""Read-only discovery and structural request-schema review."""
import copy
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import sys

from jsonschema import Draft202012Validator

binary, example, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=False)

def query(request):
    run = subprocess.run([str(binary.resolve()), 'run', '--reference'],
                         input=json.dumps(request)+'\n', text=True,
                         capture_output=True, check=True)
    response = json.loads(run.stdout)
    assert response['ok'], response
    return response['result']

description = query({'command':'describe_command','command_name':'apply'})
schema = description['request_schema']
Draft202012Validator.check_schema(schema)
validator = Draft202012Validator(schema)
requests = [json.loads(line) for line in example.read_text().splitlines() if line.strip()]
request = next(r for r in requests if r['command'] == 'apply')
validator.validate(request)
operation = query({'command':'describe_operation','operation':'surface_profile_paths_finished'})
direct = {'command':'apply','request_id':'schema-review','expected_revision':0,
          'commands':[{'command':'operation','operation':operation['contract']['example']}]}
params = direct['commands'][0]['operation']['parameters']['params']
params.update(interior={'rows':2,'pole':[0.,0.,0.],
                        'guides':[{'boundary_station':0,'control':[1.,0.,0.]}]},
              junction={'radius':.75,'support_spacing':.5,'pole_offset':[0.,0.],'segments':2},
              endings=[{'node':0,'style':'rounded','length':1.5,'tip_width':.75,
                        'depth_fraction':.5,'segments':2}],
              outlets=[{'node':1,'tolerance':1e-7}])
validator.validate(direct)
bad = copy.deepcopy(direct)
bad['commands'][0]['operation']['parameters']['params']['junction']['radius'] = {'parameter':'r'}
assert not validator.is_valid(bad), 'Direct numeric control accepted Scalar object'
bad = copy.deepcopy(direct)
bad['commands'][0]['operation']['parameters']['params']['endings'][0]['mystery'] = 1
assert not validator.is_valid(bad), 'Unknown ending field accepted'
encoded = (json.dumps(schema, sort_keys=True, separators=(',',':'))+'\n').encode()
compressed = gzip.compress(encoded, mtime=0)
(output/'apply-command-schema.json.gz').write_bytes(compressed)
summary = {'status':'passed',
 'executor':'CPU Draft202012Validator; explicit-reference discovery, not geometry execution',
 'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),
 'example':str(example), 'example_sha256':hashlib.sha256(example.read_bytes()).hexdigest(),
 'schema_sha256':hashlib.sha256(encoded).hexdigest(),
 'schema_gzip_sha256':hashlib.sha256(compressed).hexdigest(),
 'checks':['Valid Draft202012 request schema','Full parameterized example request validates',
           'All finishing families in direct request validate structurally',
           'Scalar object in direct control rejects','Unknown ending field rejects']}
(output/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
print(json.dumps(summary,indent=2))
