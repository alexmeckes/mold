#!/usr/bin/env python3
"""Upgrade the preceding attributed shoulder with thickness, bores and repetition."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
# Reuse its authoring conventions without touching its retained evidence.
source=D.parent/'curved-surface-detailing/build-fixtures.py'
exec(compile(source.read_text(),str(source),'exec'),{'__file__':__file__})
p=json.loads((D/'shoulder-program.json').read_text());steps=p['steps']
def target(step,role='faces',entity='face'):return dict(source=dict(kind='output',step=step,role=role),entity_kind=entity,min_count=1,max_count=4096)
def material(m,entity='face'):return dict(source=dict(kind='face_vertices' if entity=='vertex' else 'face_edges' if entity=='edge' else 'query',query=dict(kind='material',material=m)),entity_kind=entity,min_count=1,max_count=4096)
def edit(n,t,o):return dict(name=n,action=dict(kind='edit',target=t,operation=o))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
# Replace the formerly open trim with repeated closed fasteners.
remove={'trim_grid','trim_uv1','trim_colors','smooth_conform_trim','trim_smooth'}
steps=[s for s in steps if s['name'] not in remove and not s['name'].startswith(('atlas_','route_uv_','route_colors_','part_'))]
i=next(i for i,s in enumerate(steps) if s['name']=='body_part')
steps.insert(i,edit('finish_body',steps[i]['action']['target'],dict(kind='shell_finish',params=dict(thickness=.02,material=2,rim=dict(kind='round',width=.005,segments=3)))))
steps[i+1]['action']['target']=target('finish_body')
cable=next(s for s in steps if s['name']=='two_span_cable')['action']['params']
cable['holes']=[dict(name='bore',shape=dict(kind='rectangle',center=[0,0],size=[.035,.025]))]
# Offset source components remain isolated in document space and assemble at pivots.
steps.append(dict(name='fastener_blank',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[.085,.085,.045],divisions=[1,1,1]),origin=[3,0,0],material=3)))
steps += [game('fastener_uv1',material(3),dict(kind='project_uv',projection=dict(kind='planar',origin=[3,0,0],u=[1,.2,.3],v=[.1,1,.4]),channel=1)),game('fastener_colors',material(3),dict(kind='set_colors',rgba=[.78,.82,.88,1]))]
# Explicit sampled arched rail above the upper shoulder border.
knots=[-1.6+i*3.2/6 for i in range(7)]
def facet_height(x):
 for a,b in zip(knots,knots[1:]):
  if a-1e-9<=x<=b+1e-9:
   h=lambda v:.325*(1-(v/1.6)**2)
   return h(a)+(h(b)-h(a))*(x-a)/(b-a)
 raise ValueError(x)
rail=[[dict(parameter='width',scale=x/3.2,offset=3),1.02,facet_height(x)+.012] for x in [-1.25]+knots[1:-1]+[1.25]]
steps.append(edit('border_fasteners',material(3),dict(kind='curve_repeat',params=dict(path=rail,distribution={'Count':dict(count=7)},start_margin=0,end_margin=0,anchor=[3,0,0],source_forward=[1,0,0],source_up=[0,0,1],orientation={'Transported':dict(up=[0,0,1],twist_degrees=0)},keep_original=False))))
for m in [4,5]:
 steps += [game(f'route_uv1_{m}',material(m),dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.13,.27],v=[.17,1,.31]),channel=1)),game(f'route_colors_{m}',material(m),dict(kind='set_colors',rgba=[.07,.1,.14,1] if m==5 else [.9,.5,.12,1]))]
steps=[s for s in steps if s['name']!='body_part']
p['steps']=steps
(D/'shoulder-program.json').write_text(json.dumps(p,indent=2)+'\n')
a=json.loads((D/'assembly.json').read_text());a['parts'][1]=dict(name='fastener_mesh',selection='border_fasteners.faces',pivot=[3,0,0],sockets={});a['instances'][1]=dict(name='fasteners',part='fastener_mesh',placement=dict(kind='frame',frame=dict(translation=[0,0,0],rotation=[[1,0,0],[0,1,0],[0,0,1]])))
a['parts'][0]['selection']='finish_body.faces'
a['parts'][2]['selection']='route_colors_4.faces'
a['parts'][3]['selection']='route_colors_5.faces'
(D/'assembly.json').write_text(json.dumps(a,indent=2)+'\n')
o=json.loads((D/'export-options.json').read_text())
for m in o['materials'].values():m['double_sided']=False
(D/'export-options.json').write_text(json.dumps(o,indent=2)+'\n')
