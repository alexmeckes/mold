#!/usr/bin/env python3
"""Re-export the accepted native helmet and audit derived shading frames."""
from pathlib import Path
import json,math
D=Path(__file__).resolve().parent
exec(compile((D/'verify.py').read_text().split("p=json.loads((D/'helmet-program.json')")[0],str(D/'verify.py'),'exec'))
c=Client();c.call(dict(command='load',expected_revision=0,path=str(O/'document.json')));f=c.call(dict(command='shading_frames'))
for tri in f['normals']:
 for n in tri:assert all(math.isfinite(x) for x in n) and abs(sum(x*x for x in n)-1)<2e-5,n
for tri in f['tangents']:
 for t in tri:assert all(math.isfinite(x) for x in t) and abs(sum(x*x for x in t[:3])-1)<2e-5 and t[3] in [-1,1],t
assert all(abs(sum(n[k]*t[k] for k in range(3)))<2e-5 for ns,ts in zip(f['normals'],f['tangents']) for n,t in zip(ns,ts))
a=json.loads((D/'assembly.json').read_text());rig=json.loads((D/'rig.json').read_text());colors=[[.32,.38,.43,1],[.1,.6,.75,.4],[.95,.35,.06,1],[.18,.22,.26,1],[.06,.1,.12,1]];options=dict(pivot=[0,0,0],materials={str(i):dict(base_color=v,metallic=.45 if i!=1 else .05,roughness=.32 if i!=1 else .12,double_sided=i in[1,2],alpha_mode='BLEND' if i==1 else 'OPAQUE') for i,v in enumerate(colors)})
for name,value in [('helmet.glb',0),('helmet-open.glb',1.2)]:c.call(dict(command='export_articulated_glb',path=str(O/name),assembly=a,rig=rig,values=dict(visor_hinge=value),options=options))
stats=c.call(dict(command='inspect'))['mesh'];save('mesh-report.json',{k:stats[k] for k in ['vertices','edges','faces','triangles','components','boundary_edges','signed_volume','bounds']})
rows=[]
for material in range(5):
 for channel in [0,1]:
  d=json.loads((O/f'uv-{material}-{channel}.json').read_text());dens=[]
  for chart in range(len(d['charts'])):
   ts=[t for t in d['triangles'] if t['chart']==chart];dens.append(math.sqrt(sum(t['signed_uv_area'] for t in ts)*2048**2/sum(t['world_area'] for t in ts)))
  assert all(abs(v/128-1)<1e-5 for v in dens);rows.append(dict(material=material,channel=channel,charts=len(dens),overlaps=len(d['overlaps']),chart_density_min=min(dens),chart_density_max=max(dens),triangle_density_min=d['density_min'],triangle_density_max=d['density_max']))
save('uv-density-summary.json',dict(target_pixels_per_unit=128,texture_size=[2048,2048],materials=rows))
c.call(dict(command='view',path=str(O/'source.html')));save('export-options.json',options);save('shading-report.json',dict(triangles=len(f['normals']),normal_unit_finite=True,tangent_unit_finite=True,tangent_handedness_valid=True,tangent_normal_orthogonal=True));save('reexport-requests.json',c.records);c.close();print('shading audit and reexport passed')
