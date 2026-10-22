#!/usr/bin/env python3
"""Armored hatch with connected chamfers and segmented, double-ended vents."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n,s=1,o=0):return dict(parameter=n,scale=s,offset=o)
def target(source,entity='face',lo=1,hi=4096):return dict(source=source,entity_kind=entity,min_count=lo,max_count=hi)
def out(s,r='faces'):return target(dict(kind='output',step=s,role=r))
def mat(m):return target(dict(kind='query',query=dict(kind='material',material=m)))
def bounds(lo,hi,entity='face',count=None):return target(dict(kind='query',query=dict(kind=entity+'_bounds',min=lo,max=hi,mode='contained')),entity,count or 1,count or 4096)
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
def attrs(prefix,t,c):return [game(prefix+'_uv1',t,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.17,.21],v=[.11,1,.31]),channel=1)),game(prefix+'_color',t,dict(kind='set_colors',rgba=c))]
outline=[[-3,-2],[3,-2],[3,2],[2,2],[2,-1],[-2,-1],[-2,2],[-3,2]]
steps=[dict(name='frame_outline',action=dict(kind='profile',outer=dict(kind='polygon',points=[[par('frame_scale',x),par('frame_scale',y)] for x,y in outline]),holes=[])),edit('frame_solid',out('frame_outline'),dict(kind='extrude_profile',height=par('frame_depth')))]
# One connected network includes reentrant rails and degree-two/three endpoints.
steps += [edit('frame_finish',bounds([-2.3,-2.3,-.001],[3.4,2.3,.7],'edge',16),dict(kind='connected_bevel',width=par('bevel_width')))]
steps += attrs('frame',mat(0),[.22,.3,.39,1])
steps += [game('frame_part',bounds([-3.4,-2.3,-.01],[3.4,2.3,.7]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
# Separate closing crossbar. A partial top chain exercises clean terminations.
steps += [dict(name='crossbar_outline',action=dict(kind='append_profile',outer=dict(kind='polygon',points=[[par('frame_scale',x),y] for x,y in [[-2,4.75],[2,4.75],[2,5.25],[-1.75,5.25],[-2,5]]]),holes=[])),edit('crossbar_solid',out('crossbar_outline'),dict(kind='extrude_profile',height=par('frame_depth'))),edit('crossbar_material',bounds([-2.3,4.74,-.001],[2.3,5.26,.7]),dict(kind='set_material',material=2)),edit('crossbar_finish',bounds([-2.3,4.74,.49],[-1.7,5.26,.7],'edge',2),dict(kind='connected_bevel',width=par('bevel_width')))]
steps += attrs('crossbar',mat(2),[.28,.36,.45,1])
# Independent vented cover, modeled at x=5.5 and assembled into the frame recess.
holes=[dict(name='vent_'+str(i),shape=dict(kind='slot',center=[5.5+x,0],length=1,width=.25,segments=4)) for i,x in enumerate([-.75,.75])]
steps += [dict(name='cover_outline',action=dict(kind='append_profile',outer=dict(kind='rectangle',center=[5.5,0],size=[3.75,2.25]),holes=holes)),edit('cover_solid',out('cover_outline'),dict(kind='extrude_profile',height=par('cover_depth'))),edit('cover_material',bounds([3.6,-1.2,-.001],[7.4,1.2,.4]),dict(kind='set_material',material=3))]
for i,x in enumerate([4.25,5.75]):
 steps.append(edit('vent_'+str(i)+'_subdivide',bounds([x-.00001,-.00001,-.00001],[x+.00001,.00001,.4],'edge',1),dict(kind='loop_cut',factor=.5)))
 # .16 includes only the bottom rail half for cover_depth .25.. .3125:
 # midpoint <= .15625, while every top half extends to at least .25.
 # The near-back band is .125*(cover_depth/2), below both back rim widths.
 steps.append(edit('vent_'+str(i)+'_back_subdivide',bounds([x-.00001,-.00001,0],[x+.00001,.00001,.16],'edge',1),dict(kind='loop_cut',factor=.125)))
steps += attrs('cover',mat(3),[.47,.56,.64,1])
for i in range(2):
 steps.append(edit('vent_'+str(i)+'_front',out('cover_solid','cap'),dict(kind='edited_opening_rim',hole='vent_'+str(i),width=par('front_rim'),segments=3,profile='round',corners='miter')))
 steps.append(edit('vent_'+str(i)+'_back',bounds([3.6,-1.2,-.00001],[7.4,1.2,.00001],count=1),dict(kind='edited_opening_rim',hole='vent_'+str(i),width=par('back_rim'),segments=2,profile='round',corners='miter')))
steps += [game('cover_part',bounds([3.6,-1.2,-.001],[7.4,1.2,.4]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
steps += [dict(name='fastener',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[.16,.16,.06],divisions=[1,1,1]),origin=[0,-5,0],material=4))]
steps += attrs('fastener',mat(4),[.9,.49,.15,1])
# Legacy extrusion and loop cuts require an attribute-free document. Build and
# subdivide all independent blanks before applying any authored UV1/colors.
blank_names=['frame_outline','frame_solid','crossbar_outline','crossbar_solid',
             'crossbar_material','cover_outline','cover_solid','cover_material',
             'vent_0_subdivide','vent_0_back_subdivide',
             'vent_1_subdivide','vent_1_back_subdivide']
by_name={s['name']:s for s in steps}
steps=[by_name[n] for n in blank_names]+[s for s in steps if s['name'] not in blank_names]
params=dict(frame_scale=dict(value=1,min=1,max=1.1),frame_depth=dict(value=.5,min=.5,max=.625),bevel_width=dict(value=.04,min=.025,max=.065),cover_depth=dict(value=.25,min=.25,max=.3125),front_rim=dict(value=.04,min=.025,max=.06),back_rim=dict(value=.025,min=.02,max=.05))
save('hatch-program.json',dict(version=1,parameters=params,steps=steps))
def frame(t):return dict(translation=t,rotation=I)
def assembly(scale,depth,cover_depth):
 parts=[('frame_mesh','frame_part.faces',[0,0,0]),('crossbar_mesh','crossbar_color.faces',[0,5,0]),('cover_mesh','cover_part.faces',[5.5,0,0]),('fastener_mesh','fastener_color.faces',[0,-5,0])]
 instances=[('frame','frame_mesh',[0,0,0]),('crossbar','crossbar_mesh',[0,1.75*scale,0]),('cover','cover_mesh',[0,.25*scale,depth-cover_depth-.04])]
 for i,(x,y) in enumerate([(-1.6,-.85),(-1.6,.85),(1.6,-.85),(1.6,.85)]):instances.append(('fastener_'+str(i),'fastener_mesh',[x,.25*scale+y,depth-.01]))
 return dict(parts=[dict(name=n,selection=s,pivot=p,sockets={}) for n,s,p in parts],instances=[dict(name=n,part=p,placement=dict(kind='frame',frame=frame(t))) for n,p,t in instances])
changed=dict(frame_scale=1.1,frame_depth=.625,bevel_width=.055,cover_depth=.3125,front_rim=.055,back_rim=.035)
save('assembly.json',assembly(1,.5,.25));save('resized-assembly.json',assembly(1.1,.625,.3125));save('geometry-contract.json',dict(outline=outline,changed_parameters=changed))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.65,roughness=.38,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate([[.22,.3,.39,1],[.85,.4,.08,1],[.28,.36,.45,1],[.47,.56,.64,1],[.9,.49,.15,1]])}))
