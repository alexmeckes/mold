#!/usr/bin/env python3
"""Measure actual visor UV distortion and explicit pin constraints before packing."""
import json,math
from pathlib import Path
D=Path(__file__).resolve().parent
exec(compile((D/'verify.py').read_text().split("p=json.loads((D/'helmet-program.json')")[0],str(D/'verify.py'),'exec'))
p=json.loads((D/'helmet-program.json').read_text());geometry=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='visor_wrap')+1]+[next(s for s in p['steps'] if s['name']=='part_1')];disk=next(s for s in p['steps'] if s['name']=='uv_disk_0_1');solve=next(s for s in p['steps'] if s['name']=='uv_conformal_0_1');results={}
for name,extra in [('before',[disk]),('after',[disk,solve])]:
 c=Client();q=dict(p,steps=geometry+extra);c.apply(name,[dict(command='define_program',program=q)]);m=c.mesh();d=c.call(dict(command='uv_diagnostics',selection='part_1.faces',channel=0,texture_size=[2048,2048]))['diagnostics'];save(f'visor-uv-{name}.json',d);results[name]=sum(t['stretch_max']/t['stretch_min'] for t in d['triangles'])/len(d['triangles'])
 if name=='after':
  faces=sorted(int(k) for k,f in m['faces'].items() if f['material']==1)
  for index,corner,uv in [(0,0,[.05,.05]),(27,2,[.35,.3])]:assert all(abs(a-b)<1e-7 for a,b in zip(m['faces'][str(faces[index])]['corner_uvs'][corner],uv))
 save(f'visor-uv-{name}-requests.json',c.records);c.close()
assert results['after']<results['before'];results['explicit_pins_verified']=2;save('visor-uv-quality.json',results);print(json.dumps(results))
