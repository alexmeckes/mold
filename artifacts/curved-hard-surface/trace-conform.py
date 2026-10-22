#!/usr/bin/env python3
"""Capture target and directional hits before visor conform at resized parameters."""
from pathlib import Path
import json
D=Path(__file__).resolve().parent
exec(compile((D/'verify.py').read_text().split("p=json.loads((D/'helmet-program.json')")[0],str(D/'verify.py'),'exec'))
O=D/'verified/old-eight-column-conform-boundary';O.mkdir(parents=True,exist_ok=True)
p=json.loads((D/'helmet-program.json').read_text());next(s for s in p['steps'] if s['name']=='visor_grid')['action']['surface']['divisions']=[8,4];p['parameters']['width']['value']=2.08;p['parameters']['sharpness']['value']=.55;p['steps']=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='visor_wrap')]
for ref in [False,True]:
 c=Client(ref);c.apply('trace',[dict(command='define_program',program=p)]);m=c.mesh();prefix='conform-trace-reference' if ref else 'conform-trace-gpu';target=c.call(dict(command='extract_region',selection='refine_two.faces',cap='open'))['mesh'];save(prefix+'-target.json',target);vertices=sorted({v for f in m['faces'].values() if f['material']==1 for v in f['vertices']});hits=[]
 for v in vertices:
  pos=m['vertices'][str(v)]
  if abs(pos[0])<1e-6:hits.append(dict(vertex=v,source=pos,hit=c.call(dict(command='ray_cast',origin=[pos[0],pos[1]+1e-5,pos[2]],direction=[0,1,0]))['hit']))
 save(prefix+'-hits.json',hits);c.close()
print('trace ready')
