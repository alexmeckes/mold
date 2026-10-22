#!/usr/bin/env python3
"""Editable finished hollow enclosure with an integrated removable access hatch."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n,s=1,o=0):return dict(parameter=n,scale=s,offset=o)
def target(source,lo=1,hi=1):return dict(source=source,entity_kind='face',min_count=lo,max_count=hi)
def out(s,r='faces',hi=1):return target(dict(kind='output',step=s,role=r),hi=hi)
def normal(n):return target(dict(kind='query',query=dict(kind='normal',direction=n,min_dot=.999)))
def bounds(lo,hi):return target(dict(kind='query',query=dict(kind='face_bounds',min=lo,max=hi,mode='contained')))
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
allfaces=target(dict(kind='query',query=dict(kind='material',material=0)),hi=4096)
steps=[dict(name='body',action=dict(kind='box',size=[8,6,3]))]
steps += [game('finish_uv1',allfaces,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.125,.25],v=[.125,1,.25]),channel=1)),game('finish_color',allfaces,dict(kind='set_colors',rgba=[.22,.3,.38,1]))]
steps += [edit('cavity_inset',normal([0,0,-1]),dict(kind='inset_region',distance=.5,attribute_policy='generated_charts')),edit('cavity',out('cavity_inset','cap'),dict(kind='extrude_region',distance=-2.5,attribute_policy='generated_charts'))]
steps += [edit('status',bounds([-4,-3,1.499],[4,3,1.501]),dict(kind='profile_pocket',params=dict(anchor=[0,0,1.5],tangent=[0,1,0],profile=dict(kind='slot',center=[0,3.1],length=2,width=.3,segments=4),termination=dict(kind='blind',depth=.125),name='status_slot')))]
# Chamfered rectangle, independently parameterized horizontal hatch dimension.
points=[[-1,-1.5],[-.85,-1.7],[.85,-1.7],[1,-1.5],[1,1.5],[.85,1.7],[-.85,1.7],[-1,1.5]]
steps += [edit('hatch',out('status','rim'),dict(kind='integrated_panel_seat',params=dict(anchor=[0,0,1.5],tangent=[1,0,0],profile=dict(kind='polygon',points=[[par('half_width',x),y] for x,y in points]),exit=out('cavity','cap'),recess_depth=.25,lip_width=.3,gap=par('clearance'),cover_thickness=.15,part_spacing=2,material=1,gasket=dict(width=.12,thickness=.05,material=2))))]
steps += [edit('cover_finish',out('hatch','cover',100),dict(kind='set_material',material=3))]
params=dict(half_width=dict(value=2.25,min=1.5,max=3.2),clearance=dict(value=.05,min=.01,max=.35))
save('enclosure-program.json',dict(version=1,parameters=params,steps=steps))
parts=[dict(name=n,selection='hatch.'+n,pivot=[0,0,0],sockets={}) for n in ['body','cover','gasket']]
instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[0,0,-d],rotation=I))) for n,d in [('body',0),('cover',2),('gasket',4)]]
save('assembly.json',dict(parts=parts,instances=instances))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.6 if i!=2 else 0,roughness=.4 if i!=2 else .9,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate([[.22,.3,.38,1],[.07,.1,.13,1],[.015,.025,.03,1],[.75,.3,.06,1]])}))
save('geometry-contract.json',dict(profile_points=points,changed_parameters=dict(half_width=2.5,clearance=.075),wall_thickness=.5,recess_depth=.25,lip_width=.3,cover_thickness=.15,gasket_width=.12,gasket_thickness=.05,part_spacing=2))
