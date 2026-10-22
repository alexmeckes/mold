#!/usr/bin/env python3
"""Wall-mounted power unit: integrated closed channels, vent arrays and mounting ears."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n,s=1,o=0):return dict(parameter=n,scale=s,offset=o)
def target(source,lo=1,hi=1,kind='face'):return dict(source=source,entity_kind=kind,min_count=lo,max_count=hi)
def out(s,r='faces',hi=1):return target(dict(kind='output',step=s,role=r),hi=hi)
def normal(n):return target(dict(kind='query',query=dict(kind='normal',direction=n,min_dot=.999)))
def edge(lo,hi):return target(dict(kind='query',query=dict(kind='edge_bounds',min=lo,max=hi,mode='contained')),kind='edge')
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
allfaces=target(dict(kind='query',query=dict(kind='material',material=0)),hi=4096)
steps=[dict(name='body',action=dict(kind='box',size=[par('body_width'),6,3]))]
steps += [dict(name='power_body',action=dict(kind='define_component',selection=dict(seed=out('body','faces',64),min_count=6,max_count=4096)))]
steps += [game('uv1',allfaces,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.125,.25],v=[.125,1,.25]),channel=1)),game('color',allfaces,dict(kind='set_colors',rgba=[.22,.3,.38,1]))]
steps += [edit('cavity_inset',normal([0,0,-1]),dict(kind='inset_region',distance=.5,attribute_policy='generated_charts')),edit('cavity',out('cavity_inset','cap'),dict(kind='extrude_region',distance=-2.5,attribute_policy='generated_charts'))]
loop=[[par('body_width',-.5,1),-2],[par('body_width',.5,-1),-2],[par('body_width',.5,-1),2],[par('body_width',-.5,1),2]]
steps += [edit('channel',normal([0,0,1]),dict(kind='closed_path_feature',params=dict(anchor=[0,0,1.5],tangent=[1,0,0],path=loop,width=.2,corner='miter',feature=dict(kind='groove',depth=.1),name='perimeter')))]
# Top face normal+x tangent yields local Y=worldY. Five narrow rectangular through vents.
steps += [edit('vents',out('channel','island'),dict(kind='feature_pattern',params=dict(feature=dict(kind='pocket',params=dict(anchor=[par('vent_spacing',-2),0,1.5],tangent=[1,0,0],profile=dict(kind='rectangle',center=[0,0],size=[.22,2.4]),termination=dict(kind='through',exit=out('cavity','cap')),name='vent')),placement=dict(kind='linear',step=[par('vent_spacing'),0],count=5))))]
# Downward support: local Y=-worldY; rib surrounds all retained vent holes.
steps += [edit('reinforcement',out('cavity','cap'),dict(kind='closed_path_feature',params=dict(anchor=[0,0,1],tangent=[1,0,0],path=[[-2.7,-1.7],[2.7,-1.7],[2.7,1.7],[-2.7,1.7]],width=.15,corner='miter',feature=dict(kind='rib',height=.15),name='reinforcement')))]
for name,sign in [('left',-1),('right',1)]:
    bound=([-4.51,-3,1.5],[-3.99,3,1.5]) if sign<0 else ([3.99,-3,1.5],[4.51,3,1.5])
    steps += [edit(name+'_flange',out('channel','rim'),dict(kind='edge_flange',edge=edge(*bound),params=dict(span=[.8,5.2],reach=par('flange_reach'),thickness=.25)))]
    steps += [edit(name+'_mounts',out(name+'_flange','top'),dict(kind='feature_pattern',params=dict(feature=dict(kind='pocket',params=dict(anchor=[par('body_width',sign*.5,sign*.375),-1.5,1.5],tangent=[1,0,0],profile=dict(kind='circle',center=[0,0],radius=.25,segments=12),termination=dict(kind='through',exit=out(name+'_flange','bottom')),name=name+'_mount')),placement=dict(kind='linear',step=[0,3],count=2))))]
# A later edit consumes the live component, proving API targeting includes generated faces.
steps += [game('finish',target(dict(kind='component',name='power_body'),lo=50,hi=4096),dict(kind='set_colors',rgba=[.18,.24,.32,1]))]
params=dict(body_width=dict(value=8,min=8,max=9),vent_spacing=dict(value=.8,min=.5,max=2),flange_reach=dict(value=.75,min=.6,max=1))
save('power-unit-program.json',dict(version=1,parameters=params,steps=steps))
save('assembly.json',dict(parts=[dict(name='power_unit',selection='power_body',pivot=[0,0,0],sockets={})],instances=[dict(name='power_unit',part='power_unit',placement=dict(kind='frame',frame=dict(translation=[0,0,0],rotation=I)))]))
save('export-options.json',dict(pivot=[0,0,0],materials={'0':dict(base_color=[.22,.3,.38,1],metallic=.6,roughness=.4,double_sided=False,alpha_mode='OPAQUE')}))
save('geometry-contract.json',dict(changed_parameters=dict(body_width=9,vent_spacing=.9,flange_reach=.9),wall_thickness=.5,vent_count=5,vent_size=[.22,2.4],channel_width=.2,channel_depth=.1,rib_size=[5.4,3.4],rib_width=.15,rib_height=.15,flange_span=4.4,flange_thickness=.25,mount_radius=.25,mount_segments=12))
