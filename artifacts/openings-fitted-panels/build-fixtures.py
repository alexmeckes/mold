#!/usr/bin/env python3
"""Cosmetic sci-fi receiver: connected port rim, fitted panels and explicit charts.
Dimensions are arbitrary model units; this is a game prop, with no working mechanism.
"""
import json, math
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v): (D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n,s=1,o=0): return dict(parameter=n,scale=s,offset=o)
def target(s,e='face',lo=1,hi=4096): return dict(source=s,entity_kind=e,min_count=lo,max_count=hi)
def out(s,r='faces',e='face'): return target(dict(kind='output',step=s,role=r),e)
def mat(m,e='face'): return target(dict(kind='query' if e=='face' else 'face_vertices' if e=='vertex' else 'face_edges',query=dict(kind='material',material=m)),e)
def edit(n,t,op): return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e): return edit(n,t,dict(kind='game',edit=e))
def attrs(n,t,c): return [game(n+'_uv1',t,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.17,.21],v=[.11,1,.31]),channel=1)),game(n+'_color',t,dict(kind='set_colors',rgba=c))]
S=[dict(name='receiver_profile',action=dict(kind='profile',outer=dict(kind='rectangle',center=[0,0],size=[par('length'),1.9]),holes=[dict(name='port',shape=dict(kind='rectangle',center=[-1.25,.15],size=[1.35,.65]))])),edit('receiver_extrude',out('receiver_profile'),dict(kind='extrude_profile',height=par('depth'))),edit('receiver_material',mat(0),dict(kind='set_material',material=0))]
S+=attrs('receiver',mat(0),[.28,.38,.48,1])
S+=[edit('port_rim',out('receiver_extrude','cap'),dict(kind='opening_rim',hole='port',width=par('rim_width'),segments=4,profile='round')),edit('port_accent',out('port_rim','rim_faces'),dict(kind='set_material',material=1))]
# Independent authoring spaces keep assembly overlap separate from edit validation.
def fitted(name,x,size,panel_size,bow,base_material,panel_material,thickness):
 global S
 w,h=size
 S+=[dict(name=name+'_grid',action=dict(kind='game_surface',surface=dict(kind='grid',size=size,divisions=[6,6]),origin=[x,0,0],material=base_material))]
 controls=[]
 for z in [-.1,.1]:
  for y in [-h/2,h/2]:
   for t in [-1,0,1]: controls.append([x+t*w/2,y,z+(bow if t==0 else 0)])
 S+=[edit(name+'_curve',mat(base_material,'vertex'),dict(kind='deform',deformation=dict(kind='lattice',min=[x-w/2,-h/2,-.1],max=[x+w/2,h/2,.1],resolution=[3,2,2],control_points=controls,outside='reject')))]
 S+=[edit(name+'_smooth',mat(base_material),dict(kind='set_face_shading',shading='smooth'))]
 S+=attrs(name+'_base',mat(base_material),[.18,.23,.29,1])
 S+=[edit(name+'_base_shell',mat(base_material),dict(kind='shell_finish',params=dict(thickness=.1,material=base_material,rim=dict(kind='straight'))))]
 S+=[dict(name=name+'_panel_grid',action=dict(kind='game_surface',surface=dict(kind='grid',size=panel_size,divisions=[6,6]),origin=[x,0,1],material=panel_material))]
 S+=attrs(name+'_panel',mat(panel_material),[.62,.32,.12,1] if name=='side' else [.12,.15,.18,1])
 S+=[edit(name+'_fit',mat(panel_material),dict(kind='fitted_panel',target_selection=name+'_base_shell.faces',params=dict(projection=dict(kind='directional',direction=[0,0,-1]),max_distance=2,clearance=par('clearance'),minimum_separation=.02,thickness=thickness,normal_policy='interpolated_smooth',ambiguity='reject',material=panel_material)))]
fitted('side',6,[2.2,1.35],[1.7,.95],.3,2,3,.06)
fitted('grip',-6,[1.15,1.8],[.85,1.45],.22,4,5,.08)
S+=[dict(name='head_blank',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[.11,.11,.055],divisions=[1,1,1]),origin=[0,0,2],material=6))]
S+=attrs('head',mat(6),[.8,.85,.9,1])
S+=[edit('panel_fasteners',mat(6),dict(kind='surface_attach',target_selection='side_fit.front',params=dict(samples=[[6+x,y,1] for x in [-.6,.6] for y in [-.32,.32]],projection=dict(kind='directional',direction=[0,0,-1]),max_distance=2,normal_offset=.008,anchor=[0,0,1.9725],source_forward=[1,0,0],source_up=[0,0,1],target_forward=[1,0,0],normal_policy='hit_triangle',ambiguity='reject',keep_original=False)))]
# A textured cosmetic rail exercises explicit generated charts across differing parents.
S+=[dict(name='rail_blank',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[3,.18,.2],divisions=[1,1,1]),origin=[0,3,0],material=7))]
S+=attrs('rail',mat(7),[.22,.27,.33,1])
S+=[game('rail_top_color',target(dict(kind='query',query=dict(kind='face_bounds',min=[-1.51,2.90,.09999],max=[1.51,3.10,.10001],mode='contained'))),dict(kind='set_colors',rgba=[.7,.35,.12,1])),edit('rail_bevel',target(dict(kind='query',query=dict(kind='edge_bounds',min=[-.01,2.90,-.11],max=[.01,3.10,.11],mode='intersects')),'edge',4,4),dict(kind='prismatic_bevel',width=.035,segments=3,attribute_policy='generated_charts')),game('rail_part',mat(7),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
# Capture the complete receiver after the rim edit using bounded spatial selection.
S+=[game('receiver_part',target(dict(kind='query',query=dict(kind='face_bounds',min=[-3,-1,-.01],max=[3,1,.6],mode='contained'))),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
save('receiver-program.json',dict(version=1,parameters=dict(length=dict(value=5,min=5,max=5.4),depth=dict(value=.45,min=.45,max=.5),rim_width=dict(value=.07,min=.06,max=.08),clearance=dict(value=.04,min=.04,max=.05)),steps=S))
def frame(t=None,r=None):return dict(translation=t or [0,0,0],rotation=r or I)
parts=[('receiver_mesh','receiver_part.faces',[0,0,0]),('rail_mesh','rail_part.faces',[0,3,0]),('side_base_mesh','side_base_shell.faces',[6,0,0]),('side_panel_mesh','side_fit.faces',[6,0,0]),('grip_base_mesh','grip_base_shell.faces',[-6,0,0]),('grip_pad_mesh','grip_fit.faces',[-6,0,0]),('fastener_mesh','panel_fasteners.faces',[6,0,0])]
rot=[[math.cos(.2),-math.sin(.2),0],[math.sin(.2),math.cos(.2),0],[0,0,1]]
save('assembly.json',dict(parts=[dict(name=n,selection=s,pivot=p,sockets={}) for n,s,p in parts],instances=[dict(name=n,part=p,placement=dict(kind='frame',frame=f)) for n,p,f in [('receiver','receiver_mesh',frame()),('rail','rail_mesh',frame([0,.99,.55])),('side_base','side_base_mesh',frame([1.15,0,.54])),('side_panel','side_panel_mesh',frame([1.15,0,.54])),('grip_base','grip_base_mesh',frame([.5,-1.65,.18],rot)),('grip_pad','grip_pad_mesh',frame([.5,-1.65,.18],rot)),('fasteners','fastener_mesh',frame([1.15,0,.54]))]]))
colors=[[.22,.29,.38,1],[.9,.42,.08,1],[.12,.17,.21,1],[.4,.5,.6,1],[.1,.12,.15,1],[.05,.07,.09,1],[.75,.8,.85,1],[.15,.19,.24,1]]
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.15 if i in [4,5] else .65,roughness=.75 if i in [4,5] else .35,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate(colors)}))
