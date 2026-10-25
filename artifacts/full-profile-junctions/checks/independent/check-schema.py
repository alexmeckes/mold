import hashlib,json,pathlib,subprocess
ROOT=pathlib.Path.cwd();OUT=ROOT/'artifacts/local/full-profile-independent-review-1';binary=ROOT/'artifacts/local/full-profile-final-cli-1/mesh-cli'
requests=[{'command':'capabilities'},{'command':'describe_operation','operation':'boundary_row_control'},{'command':'describe_operation','operation':'profile_junction_patch'}]
requests += [json.loads(line) for line in (ROOT/'docs/examples/boundary-row-control.jsonl').read_text().splitlines()]
(OUT/'schema-requests.jsonl').write_text(''.join(json.dumps(x,separators=(',',':'))+'\n' for x in requests))
r=subprocess.run([str(binary),'run','--reference'],input=(OUT/'schema-requests.jsonl').read_text(),text=True,capture_output=True,check=True)
(OUT/'schema-responses.jsonl').write_text(r.stdout);(OUT/'schema-stderr.log').write_text(r.stderr);responses=[json.loads(line) for line in r.stdout.splitlines()]
assert len(responses)==len(requests) and all(r['ok'] for r in responses)
for i,kind in [(1,'boundary_row_control'),(2,'profile_junction_patch')]:
 description=responses[i]['result'];assert description['contract']['native_capability']=='full_profile_junctions_v1'
 for shape in ['operation','selection_operation','program_edit']:assert description['schemas'][shape]['properties']['kind']['const']==kind
 assert description['schemas']['program_edit']['$defs']['Scalar']
example=responses[3:];assert [len(example[i]['result']['references']) for i in [2,3,4]]==[2,2,1]
for i,revision in [(5,1),(7,2)]:
 r=example[i]['result'];assert r['revision']==revision;assert [r['mesh'][k] for k in ['vertices','edges','faces']]==[25,40,16]
summary={'status':'passed','executor':'explicit-reference','binary':str(binary.relative_to(ROOT)),'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),'responses':len(responses),'all_ok':True,'operations':['boundary_row_control','profile_junction_patch'],'schemas':['operation','selection_operation','program_edit'],'row_example':{'requests':8,'controls':2,'row_0':2,'pinned':1,'vertices':25,'edges':40,'faces':16,'revisions':[1,2]}}
(OUT/'schema-summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary))
