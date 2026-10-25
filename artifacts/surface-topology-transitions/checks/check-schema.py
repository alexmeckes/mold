"""Read-only runtime discovery and structural request-schema review."""
import copy, gzip, hashlib, json, subprocess, sys
from pathlib import Path
from jsonschema import Draft202012Validator
binary, example, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=False)
def query(request):
    run = subprocess.run([str(binary.resolve()), 'run', '--reference'], input=json.dumps(request)+'\n', text=True, capture_output=True, check=True)
    response = json.loads(run.stdout)
    assert response['ok'], response
    return response['result']
schema=query({'command':'describe_command','command_name':'apply'})['request_schema']
Draft202012Validator.check_schema(schema)
validator=Draft202012Validator(schema)
requests=[json.loads(line) for line in example.read_text().splitlines() if line.strip()]
for request in requests:
    if request['command']=='apply': validator.validate(request)
checks=['Runtime Draft202012 request schema valid','Full parameterized example apply requests validate']
for name in ['generated_pole_patch','controlled_shoulder_transition','tangent_junction_patch']:
    desc=query({'command':'describe_operation','operation':name})
    if name in ['generated_pole_patch','tangent_junction_patch']: assert desc['contract']['face_roles']==['faces','patch']
    else: assert 'Annulus replacement creates continuous interior edges with seam false and crease zero.' in desc['contract']['attribute_policy']
    direct={'command':'apply','request_id':'schema-review','expected_revision':0,'commands':[{'command':'operation','operation':desc['contract']['example']}]}
    validator.validate(direct)
    bad=copy.deepcopy(direct)
    bad['commands'][0]['operation']['parameters']['params']['mystery']=1
    assert not validator.is_valid(bad), name
    bad=copy.deepcopy(direct)
    p=bad['commands'][0]['operation']['parameters']['params']
    if name=='tangent_junction_patch': p['blend_extent']={'parameter':'r'}
    else: p['anchor_tolerance']={'parameter':'r'}
    assert not validator.is_valid(bad), name
    checks.extend([name+': direct contract example valid',name+': unknown field rejected',name+': Scalar object in direct f64 field rejected'])
encoded=(json.dumps(schema,sort_keys=True,separators=(',',':'))+'\n').encode(); compressed=gzip.compress(encoded,mtime=0)
(output/'apply-command-schema.json.gz').write_bytes(compressed)
summary=dict(status='passed',executor='CPU Draft202012Validator; explicit-reference discovery, not geometry execution',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),example=str(example),example_sha256=hashlib.sha256(example.read_bytes()).hexdigest(),schema_sha256=hashlib.sha256(encoded).hexdigest(),schema_gzip_sha256=hashlib.sha256(compressed).hexdigest(),checks=checks)
(output/'summary.json').write_text(json.dumps(summary,indent=2)+'\n'); print(json.dumps(summary,indent=2))
