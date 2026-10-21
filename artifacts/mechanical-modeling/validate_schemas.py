"""Run with Python jsonschema==4.25.1; validates recorded requests and rejection examples."""
import json, sys
from pathlib import Path
from jsonschema import Draft202012Validator
root=Path(sys.argv[1])
count=0
for path in root.glob('*/schema.json'):
    bundle=json.loads(path.read_text());schemas=bundle['schemas']
    for schema in schemas.values():Draft202012Validator.check_schema(schema)
    request=Draft202012Validator(schemas['request']);program=Draft202012Validator(schemas['program']);operation=Draft202012Validator(schemas['operation'])
    for line in path.with_name('commands.jsonl').read_text().splitlines():request.validate(json.loads(line));count+=1
    for c in bundle['contracts'].values():operation.validate(c['example']);count+=1
    for bad in [{'command':'schema','extra':1},{'command':'apply','request_id':'x','expected_revision':'0','commands':[]},{'command':'ray_cast','origin':[0,0],'direction':[0,0,1]}]:assert not request.is_valid(bad)
    for fixture in Path(__file__).parent.glob('*-program.json'):
        p=json.loads(fixture.read_text());program.validate(p)
        p['steps'][0]['action']['kind']='unknown';assert not program.is_valid(p)
print(f'Validated {count} API requests/operation examples, all schema documents, programs and negative syntax cases.')
