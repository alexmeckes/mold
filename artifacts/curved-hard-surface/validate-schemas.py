#!/usr/bin/env python3
"""Validate generated schemas, contract examples, and the checked-in API walkthrough."""
import json, subprocess
from pathlib import Path
import jsonschema
ROOT=Path(__file__).resolve().parents[2]
OUT=Path(__file__).resolve().parent/'validation'
OUT.mkdir(exist_ok=True)
run=subprocess.run([str(ROOT/'target/release/mesh-cli'),'run','--reference'],input='{"command":"schema"}\n',text=True,capture_output=True,check=True)
response=json.loads(run.stdout);assert response['ok'],response
bundle=response['result'];schemas=bundle['schemas']
for schema in schemas.values():jsonschema.Draft202012Validator.check_schema(schema)
for name,contract in bundle['contracts'].items():jsonschema.validate(contract['example'],schemas['operation'])
requests=[json.loads(line) for line in (ROOT/'docs/examples/curved-hard-surface.jsonl').read_text().splitlines() if line.strip()]
for request in requests:jsonschema.validate(request,schemas['request'])
program=Path(__file__).resolve().parent/'helmet-program.json'
if program.exists():jsonschema.validate(json.loads(program.read_text()),schemas['program'])
(OUT/'schemas.json').write_text(json.dumps(bundle,indent=2)+'\n')
report={'schemas':len(schemas),'operation_examples':len(bundle['contracts']),'game_contracts':len(bundle['game_contracts']),'walkthrough_requests':len(requests),'helmet_program_validated':program.exists()}
(OUT/'schema-report.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
