#!/usr/bin/env python3
"""Equipment housing: finished pockets, raised pads and routed grooves/ribs."""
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
# Finish both ends of the blind status recess; rounds share the remaining walls.
steps += [edit('status_mouth',out('hatch','rim'),dict(kind='pocket_finish',params=dict(boundary=dict(kind='hole',name='status_slot'),width=par('finish_width'),segments=3,profile='round')))]
steps += [edit('status_floor',out('status','floor'),dict(kind='pocket_finish',params=dict(boundary=dict(kind='outer'),width=par('finish_width'),segments=3,profile='round')))]
# Remove the sharp inner edge of the support lip, clear of the gasket footprint.
steps += [edit('lip_finish',out('hatch','lip'),dict(kind='pocket_finish',params=dict(boundary=dict(kind='hole',name='panel_aperture'),width=.025,segments=3,profile='round')))]
# Two raised pads inside the original top face, beyond the access cover.
for i,y in enumerate([-2.,2.]):
    steps += [edit(f'pad_{i}',bounds([-4,-3,1.499],[4,3,1.501]),dict(kind='raised_profile',params=dict(anchor=[0,0,1.5],tangent=[1,0,0],profile=dict(kind='rectangle',center=[3.15,y],size=[.6,.6]),height=par('pad_height'),name=f'pad_{i}')))]
steps += [edit('panel_line',bounds([-4,-3,1.499],[4,3,1.501]),dict(kind='path_feature',params=dict(anchor=[0,0,1.5],tangent=[1,0,0],path=[[-2.5,-2.5],[2.2,-2.5],[2.5,-2.2]],width=par('groove_width'),feature=dict(kind='groove',depth=.08),name='panel_line')))]
# The underside frame faces downward, so local Y is -world Y.
steps += [edit('underside_rib',out('hatch','exit_rim'),dict(kind='path_feature',params=dict(anchor=[0,0,1],tangent=[1,0,0],path=[[2.9,-1.5],[2.9,1.5],[2.6,1.8]],width=.16,feature=dict(kind='rib',height=.2),name='reinforcement')))]
# Final semantic body selection includes all subsequent generated feature faces.
body_target=bounds([-4,-3,-1.501],[4,3,2.01]);body_target['min_count']=40;body_target['max_count']=4096
steps += [game('body_finish',body_target,dict(kind='set_colors',rgba=[.18,.24,.32,1]))]
params=dict(finish_width=dict(value=.02,min=.005,max=.08),pad_height=dict(value=.2,min=.05,max=.4),groove_width=dict(value=.12,min=.05,max=.8),half_width=dict(value=2.25,min=1.5,max=3.2),clearance=dict(value=.05,min=.01,max=.35))
save('enclosure-program.json',dict(version=1,parameters=params,steps=steps))
parts=[dict(name=n,selection=('body_finish.faces' if n=='body' else 'hatch.'+n),pivot=[0,0,0],sockets={}) for n in ['body','cover','gasket']]
instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[0,0,-d],rotation=I))) for n,d in [('body',0),('cover',2),('gasket',4)]]
save('assembly.json',dict(parts=parts,instances=instances))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.6 if i!=2 else 0,roughness=.4 if i!=2 else .9,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate([[.22,.3,.38,1],[.07,.1,.13,1],[.015,.025,.03,1],[.75,.3,.06,1]])}))
save('geometry-contract.json',dict(profile_points=points,changed_parameters=dict(half_width=2.5,clearance=.075,finish_width=.025,pad_height=.3,groove_width=.18),wall_thickness=.5,recess_depth=.25,lip_width=.3,cover_thickness=.15,gasket_width=.12,gasket_thickness=.05,part_spacing=2))
