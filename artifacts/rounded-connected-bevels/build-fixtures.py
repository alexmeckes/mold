#!/usr/bin/env python3
"""Build count-checked editable equipment housing fixtures; no modeling engine imports."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n,s=1,o=0):return dict(parameter=n,scale=s,offset=o)
def target(source,entity='face',lo=1,hi=4096):return dict(source=source,entity_kind=entity,min_count=lo,max_count=hi)
def out(s,r='faces'):return target(dict(kind='output',step=s,role=r),hi=1 if r in ['cap','inset'] else 4096)
def mat(m):return target(dict(kind='query',query=dict(kind='material',material=m)))
def bounds(lo,hi,entity='face',count=None):return target(dict(kind='query',query=dict(kind=entity+'_bounds',min=lo,max=hi,mode='contained')),entity,count or 1,count or 4096)
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
def attrs(prefix,t,c):return [game(prefix+'_uv1',t,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.17,.21],v=[.11,1,.31]),channel=1)),game(prefix+'_color',t,dict(kind='set_colors',rgba=c))]
outline=[[-3,-2],[3,-2],[3,1],[2,2],[-3,2],[-3,.75],[-2.5,.75],[-2.5,-.75],[-3,-.75]]
steps=[dict(name='housing_outline',action=dict(kind='profile',outer=dict(kind='polygon',points=[[par('housing_scale',x),par('housing_scale',y)] for x,y in outline]),holes=[])),edit('housing_solid',out('housing_outline'),dict(kind='extrude_profile',height=par('housing_depth')))]
holes=[dict(name='vent_0',shape=dict(kind='slot',center=[4.75,.5],length=1,width=.25,segments=4)),dict(name='vent_1',shape=dict(kind='slot',center=[6.25,.5],length=1,width=.25,segments=4)),dict(name='grip',shape=dict(kind='slot',center=[5.5,-.5],length=2.5,width=.375,segments=4))]
steps += [dict(name='cover_outline',action=dict(kind='append_profile',outer=dict(kind='rectangle',center=[5.5,0],size=[4.25,2.75]),holes=holes)),edit('cover_solid',out('cover_outline'),dict(kind='extrude_profile',height=par('cover_depth'))),edit('cover_material',bounds([3.36,-1.4,-.001],[7.7,1.4,.5]),dict(kind='set_material',material=3))]
# Author channels before finishing so the audit observes real transfer.
steps += attrs('housing',mat(0),[.18,.26,.34,1])+attrs('cover',mat(3),[.46,.55,.63,1])
steps += [edit('housing_finish',bounds([-3.4,-2.3,-.001],[3.34,2.3,1.1],'edge',27),dict(kind='rounded_bevel',width=par('bevel_width'),segments=4))]
steps += [game('housing_part',bounds([-3.4,-2.3,-.001],[3.34,2.3,1.1]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
for i,(hole,w,segments,material) in enumerate([('vent_0','front_rim',3,1),('vent_1','back_rim',2,2),('grip','front_rim',4,4)]):
 name=hole+'_front'
 steps += [edit(name,out('cover_solid','cap'),dict(kind='edited_opening_rim',hole=hole,width=par(w),segments=segments,profile='round',corners='miter')),edit(name+'_material',out(name,'rim_faces'),dict(kind='set_material',material=material))]
 steps += [edit(hole+'_back',bounds([3.36,-1.4,-.00001],[7.7,1.4,.00001],count=1),dict(kind='edited_opening_rim',hole=hole,width=par('back_rim'),segments=2,profile='round',corners='miter'))]
steps += [game('cover_part',bounds([3.36,-1.4,-.001],[7.7,1.4,.5]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
steps += [dict(name='support',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[.25,.25,.45],divisions=[1,1,1]),origin=[9,0,0],material=5))]+attrs('support',mat(5),[.32,.36,.4,1])
params=dict(housing_scale=dict(value=1,min=1,max=1.1),housing_depth=dict(value=.8,min=.8,max=1),bevel_width=dict(value=.065,min=.065,max=.09),cover_depth=dict(value=.25,min=.25,max=.3125),front_rim=dict(value=.04,min=.025,max=.055),back_rim=dict(value=.025,min=.02,max=.04))
# The affine-channel probe precedes the cavity: Boolean currently requires
# constant optional source channels. The final assembly authors affine UV1 after
# Boolean reconstruction while this separate replay proves rounded transfer.
probe_steps=json.loads(json.dumps(steps))
# Distinct source cap palettes expose cross-chart averaging in rounded transfer.
probe_at=next(i for i,s in enumerate(probe_steps) if s['name']=='housing_finish')
probe_steps[probe_at:probe_at]=[game('probe_top_color',out('housing_solid','cap'),dict(kind='set_colors',rgba=[.8,.2,.1,1])),edit('probe_top_material',out('housing_solid','cap'),dict(kind='set_material',material=1)),game('probe_bottom_color',bounds([-3.4,-2.3,-.00001],[3.34,2.3,.00001],count=1),dict(kind='set_colors',rgba=[.1,.3,.8,1])),edit('probe_bottom_material',bounds([-3.4,-2.3,-.00001],[3.34,2.3,.00001],count=1),dict(kind='set_material',material=2))]
round_index=next(i for i,s in enumerate(probe_steps) if s['name']=='housing_finish')
probe_steps.insert(round_index+1,edit('housing_round_shading',out('housing_finish','bevel_faces'),dict(kind='set_face_shading',shading='smooth')))
save('rounded-probe-program.json',dict(version=1,parameters=params,steps=probe_steps))
authored=[s for s in steps if s['name'] in ['housing_uv1','housing_color','cover_uv1','cover_color']]
steps=[s for s in steps if s not in authored]
round_index=next(i for i,s in enumerate(steps) if s['name']=='housing_finish')
cavity=[edit('cavity_inset',out('housing_solid','cap'),dict(kind='inset_region',distance=.0625)),edit('housing_cavity',out('cavity_inset','inset'),dict(kind='extrude_region',distance=-.55)),edit('housing_round_shading',out('housing_finish','bevel_faces'),dict(kind='set_face_shading',shading='smooth'))]
steps[round_index+1:round_index+1]=cavity+authored
# Region-generated cavity walls are new output roles, not descendants of every
# earlier face role. Material0 uniquely identifies the complete final housing.
next(s for s in steps if s['name']=='housing_part')['action']['target']=mat(0)
save('housing-program.json',dict(version=1,parameters=params,steps=steps))
def assembly(depth,cover):
 parts=[dict(name='housing_mesh',selection='housing_part.faces',pivot=[0,0,0],sockets={}),dict(name='cover_mesh',selection='cover_part.faces',pivot=[5.5,0,0],sockets={}),dict(name='support_mesh',selection='support_color.faces',pivot=[9,0,0],sockets={})]
 instances=[dict(name='housing',part='housing_mesh',placement=dict(kind='frame',frame=dict(translation=[0,0,0],rotation=I))),dict(name='cover',part='cover_mesh',placement=dict(kind='frame',frame=dict(translation=[0,0,depth-.1],rotation=I)))]
 for i,(x,y) in enumerate([(-1.65,-1.05),(-1.65,1.05),(1.65,-1.05),(1.65,1.05)]):instances.append(dict(name='support_'+str(i),part='support_mesh',placement=dict(kind='frame',frame=dict(translation=[x,y,depth-.325],rotation=I))))
 return dict(parts=parts,instances=instances)

changed=dict(housing_scale=1.1,housing_depth=1,bevel_width=.08,cover_depth=.3125,front_rim=.05,back_rim=.035)
save('assembly.json',assembly(.8,.25));save('resized-assembly.json',assembly(1,.3125));save('geometry-contract.json',dict(outline=outline,changed_parameters=changed))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.65,roughness=.38,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate([[.18,.26,.34,1],[.9,.38,.06,1],[.15,.38,.48,1],[.46,.55,.63,1],[.1,.12,.14,1],[.32,.36,.4,1]])}))
