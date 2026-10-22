#!/usr/bin/env python3
"""Audit complete API catalogues, actual request logs, examples and local links."""
import argparse,hashlib,importlib.util,json,re,subprocess
from pathlib import Path
import jsonschema
R=Path(__file__).resolve().parents[2];D=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('audit',R/'artifacts/shell-finishing/verify-schema.py');audit=importlib.util.module_from_spec(spec);spec.loader.exec_module(audit)
p=argparse.ArgumentParser();p.add_argument('--out',type=Path,required=True);p.add_argument('--requests',type=Path,action='append',default=[]);a=p.parse_args();O=a.out
assert not O.exists() or not any(O.iterdir()),'choose fresh output directory'
cli=R/'target/release/mesh-cli';r=subprocess.run([str(cli),'run','--reference'],input='{"command":"capabilities"}\n{"command":"schema"}\n',capture_output=True,text=True,check=True);records=[json.loads(s) for s in r.stdout.splitlines()];assert all(v['ok'] for v in records);cap,bundle=[v['result'] for v in records]
assert {'concave_profile_offsets_v1','shaped_opening_rims_v1','panel_seats_v1','profile_append_v1'} <=set(cap['document_capabilities'])
validators={}
for key,schema in bundle['schemas'].items():jsonschema.Draft202012Validator.check_schema(schema);validators[key]=jsonschema.Draft202012Validator(schema)
ops=audit.kinds(bundle['schemas']['operation']);assert ops==set(bundle['contracts'])==set(cap['operations']) and len(ops)==62
for name,contract in bundle['contracts'].items():
 assert contract['selection'] and contract['constraints'];validators['operation'].validate(contract['example']);assert contract['example']['kind']==name
requests=[]
for file in sorted((R/'docs/examples').glob('*.jsonl'))+a.requests:
 v=[json.loads(s) for s in file.read_text().splitlines() if s.strip()] if file.suffix=='.jsonl' else json.loads(file.read_text())
 for value in v if isinstance(v,list) else [v]:requests.append(value.get('request',value))
for req in requests:validators['request'].validate(req)
for file,key in [('enclosure-program.json','program'),('assembly.json','assembly'),('export-options.json','glb_options')]:validators[key].validate(json.loads((D/file).read_text()))
docs=[R/'README.md',R/'docs/README.md',R/'docs/architecture.md',R/'docs/implementation-plan.md',R/'docs/concave-profile-offsets.md',R/'docs/shaped-opening-rims.md',R/'docs/panel-seats.md',R/'docs/append-profiles.md',R/'docs/shaped-openings-panel-seats.md',D/'README.md',D/'verification.md']
links=audit.doc_links([f for f in docs if f.exists()])
# Validate JSON examples against their appropriate public API layer.
doc_examples=0
for name,layer in [('concave-profile-offsets.md','operation'),('shaped-opening-rims.md','operation'),('panel-seats.md','operation'),('append-profiles.md','operation')]:
 for text in re.findall(r'```json\n(.*?)\n```',(R/'docs'/name).read_text(),re.S):
  value=json.loads(text)
  if 'command' in value:validators['request'].validate(value)
  elif layer=='operation' and 'parameters' in value:validators['operation'].validate(value)
  elif value.get('kind')=='append_profile' and 'outer' in value:validators['program'].validate(dict(version=1,parameters={},steps=[dict(name='example',action=value)]))
  elif 'steps' in value:validators['program'].validate(value)
  else:validators['program'].validate(dict(version=1,parameters={},steps=[dict(name='example',action=dict(kind='edit',target=dict(source=dict(kind='query',query=dict(kind='material',material=3)),entity_kind='face',min_count=1,max_count=512),operation=value))]))
  doc_examples+=1
O.mkdir(parents=True,exist_ok=True)
for name,value in [('schema.json',bundle),('capabilities.json',cap),('local-links.json',links),('report.json',dict(status='pass',schema_count=len(validators),operations=len(ops),game_contracts=len(bundle['game_contracts']),requests=len(requests),document_json_examples=doc_examples,local_links=len(links),documents=[str(f.relative_to(R)) for f in docs if f.exists()],binary_sha256=hashlib.sha256(cli.read_bytes()).hexdigest()))]:
 (O/name).write_text(json.dumps(value,indent=2)+'\n')
print((O/'report.json').read_text())
