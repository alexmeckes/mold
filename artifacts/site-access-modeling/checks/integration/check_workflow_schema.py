import json,subprocess,sys
from pathlib import Path
ROOT=Path.cwd();sys.path.insert(0,str(ROOT/'scripts'))
from environment_access import recipe
OUT=Path(__file__).parent
spec=recipe(json.loads((ROOT/'docs/examples/environment-access/controls.json').read_text())[sys.argv[1] if len(sys.argv)>1 else 'baseline'])
kinds=['terrain_corridor','terrain_earthwork','retaining_wall','stairs']
requests=[{'command':'describe_operation','operation':k} for k in kinds]
p=subprocess.run([str(ROOT/'target/release/mesh-cli'),'run','--reference'],input=''.join(json.dumps(r)+'\n' for r in requests),text=True,capture_output=True,check=True)
(OUT/'workflow-discovery.jsonl').write_text(p.stdout)
responses=[json.loads(line) for line in p.stdout.splitlines()]
print(json.dumps(responses[0])[:300])
def check(v,s,defs,path='$'):
    if '$ref' in s:return check(v,defs[s['$ref'].split('/')[-1]],defs,path)
    for union in ['oneOf','anyOf']:
        if union in s:
            errors=[]
            for option in s[union]:
                try:check(v,option,defs,path);return
                except AssertionError as e:errors.append(str(e))
            raise AssertionError(f'{path}: no schema branch: {errors}')
    if 'const' in s:assert v==s['const'],(path,v,s['const'])
    if 'enum' in s:assert v in s['enum'],(path,v,s['enum'])
    t=s.get('type')
    if isinstance(t,list):
        return check(v,dict(s,type=next((x for x in t if (x=='null' and v is None) or (x!='null' and v is not None)),t[0])),defs,path)
    if t=='object':
        assert isinstance(v,dict),(path,t,v)
        assert set(s.get('required',[]))<=v.keys(),(path,'required',s.get('required'),list(v))
        props=s.get('properties',{})
        if s.get('additionalProperties') is False:assert v.keys()<=props.keys(),(path,'unknown',v.keys()-props.keys())
        for k,x in v.items():
            if k in props:check(x,props[k],defs,path+'.'+k)
    elif t=='array':
        assert isinstance(v,list),(path,t,v)
        assert len(v)>=s.get('minItems',0),(path,'too short')
        assert len(v)<=s.get('maxItems',float('inf')),(path,'too long')
        for i,x in enumerate(v):check(x,s.get('prefixItems',[s.get('items',{})]*len(v))[i],defs,f'{path}[{i}]')
    elif t=='number':assert isinstance(v,(int,float)) and not isinstance(v,bool),(path,t,v)
    elif t=='integer':assert isinstance(v,int) and not isinstance(v,bool),(path,t,v)
    elif t=='string':assert isinstance(v,str),(path,t,v)
    elif t=='null':assert v is None,(path,t,v)
    elif t=='boolean':assert isinstance(v,bool),(path,t,v)
    if isinstance(v,(int,float)):
        assert v>=s.get('minimum',-float('inf')) and v<=s.get('maximum',float('inf')),(path,'number range')
discovery={k:r['result'] for k,r in zip(kinds,responses) if r['ok']}
checked=[]
for step in spec['program']['steps']:
    action=step['action'];edit=action.get('operation',action);kind=edit['kind']
    if kind in kinds:
        api='program_action' if kind=='stairs' else 'program_edit'
        schema=discovery[kind]['schemas'][api]
        check(edit,schema,schema.get('$defs',{}),step['name'])
        checked.append(dict(step=step['name'],kind=kind,api=api))
assert {x['kind'] for x in checked}==set(kinds)
(OUT/('workflow-schema-check-'+(sys.argv[1] if len(sys.argv)>1 else 'baseline')+'.json')).write_text(json.dumps({'ok':True,'checks':checked,'executor':'reference discovery; structural schema validation of typed program shapes'},indent=2)+'\n')
print('Workflow typed shapes checked:',len(checked))
