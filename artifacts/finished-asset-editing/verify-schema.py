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
assert {'surface_attachments_v1','prismatic_bevel_v1','curved_quad_editing_v1'} <=set(cap['document_capabilities'])
validators={}
for key,schema in bundle['schemas'].items():jsonschema.Draft202012Validator.check_schema(schema);validators[key]=jsonschema.Draft202012Validator(schema)
ops=audit.kinds(bundle['schemas']['operation']);assert ops==set(bundle['contracts'])==set(cap['operations']) and len(ops)==56
for name,contract in bundle['contracts'].items():
 assert contract['selection'] and contract['constraints'];validators['operation'].validate(contract['example']);assert contract['example']['kind']==name
requests=[]
for file in sorted((R/'docs/examples').glob('*.jsonl'))+a.requests:
 v=[json.loads(s) for s in file.read_text().splitlines() if s.strip()] if file.suffix=='.jsonl' else json.loads(file.read_text())
 for value in v if isinstance(v,list) else [v]:requests.append(value.get('request',value))
for req in requests:validators['request'].validate(req)
for file,key in [('forearm-program.json','program'),('assembly.json','assembly'),('export-options.json','glb_options')]:validators[key].validate(json.loads((D/file).read_text()))
docs=[R/'README.md',R/'docs/README.md',R/'docs/architecture.md',R/'docs/implementation-plan.md',R/'crates/mesh-model/README.md',R/'crates/mesh-document/README.md',R/'docs/finished-asset-editing.md',R/'docs/curved-hard-surface.md',R/'docs/quad-and-hard-surface-modeling.md',R/'docs/surface-attachments.md',D/'README.md',D/'verification.md']
links=audit.doc_links([f for f in docs if f.exists()])
# New guide's parameterized operation example is also validated as a real program.
for text in re.findall(r'```json\n(.*?)\n```',(R/'docs/surface-attachments.md').read_text(),re.S):
 op=json.loads(text);validators['program'].validate(dict(version=1,parameters=dict(clearance=dict(value=.01,min=.001,max=.1)),steps=[dict(name='example',action=dict(kind='edit',target=dict(source=dict(kind='query',query=dict(kind='material',material=3)),entity_kind='face',min_count=1,max_count=100),operation=op))]))
O.mkdir(parents=True,exist_ok=True)
for name,value in [('schema.json',bundle),('capabilities.json',cap),('local-links.json',links),('report.json',dict(status='pass',schema_count=len(validators),operations=len(ops),game_contracts=len(bundle['game_contracts']),requests=len(requests),local_links=len(links),documents=[str(f.relative_to(R)) for f in docs if f.exists()],binary_sha256=hashlib.sha256(cli.read_bytes()).hexdigest()))]:
 (O/name).write_text(json.dumps(value,indent=2)+'\n')
print((O/'report.json').read_text())
