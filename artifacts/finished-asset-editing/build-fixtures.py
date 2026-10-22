#!/usr/bin/env python3
"""Parameterized robot forearm demonstrating finished-asset editing contracts."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def par(n='width',s=1,o=0):return dict(parameter=n,scale=s,offset=o)
def target(source,entity='face',lo=1,hi=4096):return dict(source=source,entity_kind=entity,min_count=lo,max_count=hi)
def mat(m,entity='face'):return target(dict(kind='face_vertices' if entity=='vertex' else 'face_edges' if entity=='edge' else 'query',query=dict(kind='material',material=m)),entity)
def out(s,r='faces',entity='face'):return target(dict(kind='output',step=s,role=r),entity)
def bounds(lo,hi,entity='face',count=None):return target(dict(kind='query',query=dict(kind=entity+'_bounds',min=lo,max=hi,mode='contained')),entity,1,count or 4096)
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
def attrs(prefix,t,color):return [game(prefix+'_uv1',t,dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,.17,.21],v=[.11,1,.31]),channel=1)),game(prefix+'_color',t,dict(kind='set_colors',rgba=color))]
steps=[dict(name='cover_grid',action=dict(kind='game_surface',surface=dict(kind='grid',size=[par(),3.6],divisions=[6,6]),origin=[0,0,0],material=0))]
controls=[]
for z in [-.1,.1]:
 for y in [-1.8,1.8]:
  for x in [-1,0,1]:controls.append([par(s=x*.5) if x else 0,y,z+(.6 if x==0 else 0)+.045*x*y/1.8])
steps += [edit('curve_cover',mat(0,'vertex'),dict(kind='deform',deformation=dict(kind='lattice',min=[par(s=-.5),-1.8,-.1],max=[par(s=.5),1.8,.1],resolution=[3,2,2],control_points=controls,outside='reject')))]
steps += attrs('cover',mat(0),[.42,.52,.61,1])
steps += [edit('left_support',bounds([-1.3,-1.80001,-.2],[-.79,-1.79999,.6],'edge',1),dict(kind='curved_loop_cut_reprofile',factor=.2)),edit('slide_left_support',out('left_support','edges.cut_edges','edge'),dict(kind='curved_edge_slide',direction=[-1,0,0],min_dot=.8,factor=.15)),edit('right_support',bounds([.79,-1.80001,-.2],[1.3,-1.79999,.6],'edge',1),dict(kind='curved_loop_cut_reprofile',factor=.8))]
steps += [game('panel_region',bounds([-.43,-1.21,-.1],[.43,1.21,.6]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0)),edit('recess_panel',out('panel_region'),dict(kind='surface_region',inset=.01,depth=par('panel_depth',-1))),edit('panel_material',out('recess_panel','cap'),dict(kind='set_material',material=1)),edit('panel_border',out('recess_panel','border'),dict(kind='set_material',material=2)),edit('finish_cover',bounds([-1.3,-1.81,-.2],[1.3,1.81,.6]),dict(kind='shell_finish',params=dict(thickness=.025,material=2,rim=dict(kind='round',width=.004,segments=3))))]
# Holed prismatic cuff in separate authoring space; two assembly instances.
steps += [dict(name='cuff_profile',action=dict(kind='profile',outer=dict(kind='rectangle',center=[4,0],size=[2.6,.95]),holes=[dict(name='arm_opening',shape=dict(kind='rectangle',center=[4,0],size=[2.15,.62]))])),edit('cuff_extrude',out('cuff_profile'),dict(kind='extrude_profile',height=.22)),edit('cuff_material',bounds([2.6,-.6,-.01],[5.4,.6,.3]),dict(kind='set_material',material=4))]
steps += [game('cuff_color_before',mat(4),dict(kind='set_colors',rgba=[.12,.17,.22,1]))]
# Mid-height bounds select all four bore edges; cap-boundary edges are excluded.
steps += [edit('cuff_bevel',target(dict(kind='query',query=dict(kind='edge_bounds',min=[2.92499,-.31001,.10],max=[5.07501,.31001,.12],mode='intersects')),'edge',4,4),dict(kind='prismatic_bevel',width=.045,segments=4))]
steps += attrs('cuff_final',mat(4),[.12,.17,.22,1])
steps += [game('cuff_part',mat(4),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0))]
steps += [dict(name='head_blank',action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[.10,.10,.045],divisions=[1,1,1]),origin=[0,0,1.5],material=3))]
steps += attrs('head',mat(3),[.92,.48,.12,1])
params=dict(samples=[[par(s=x/2.4),y,1] for x in [-.9,.9] for y in [-1.23,.17,1.28]],projection=dict(kind='directional',direction=[0,0,-1]),max_distance=2,normal_offset=.008,anchor=[0,0,1.4775],source_forward=[1,0,0],source_up=[0,0,1],target_forward=[1,0,0],normal_policy='hit_triangle',ambiguity='reject',keep_original=False)
steps += [edit('seated_heads',mat(3),dict(kind='surface_attach',target_selection='finish_cover.faces',params=params))]
# Profile/extrusion legacy constructors run before attributed independent surfaces.
steps=[s for s in steps if s['name'].startswith('cuff_')]+[s for s in steps if not s['name'].startswith('cuff_')]
save('forearm-program.json',dict(version=1,parameters=dict(width=dict(value=2.4,min=2.4,max=2.5),panel_depth=dict(value=.025,min=.02,max=.035)),steps=steps))
def frame(t=None,r=None):return dict(translation=t or [0,0,0],rotation=r or I)
rot=[[1,0,0],[0,0,-1],[0,1,0]]
save('assembly.json',dict(parts=[dict(name=n,selection=s,pivot=p,sockets={}) for n,s,p in [('cover_mesh','finish_cover.faces',[0,0,0]),('cuff_mesh','cuff_part.faces',[4,0,.11]),('head_mesh','seated_heads.faces',[0,0,0])]],instances=[dict(name=n,part=p,placement=dict(kind='frame',frame=f)) for n,p,f in [('cover','cover_mesh',frame()),('heads','head_mesh',frame()),('wrist_cuff','cuff_mesh',frame([0,-1.7,-.18],rot)),('elbow_cuff','cuff_mesh',frame([0,1.7,-.18],rot))]]))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.65,roughness=.38,double_sided=False,alpha_mode='OPAQUE') for i,c in enumerate([[.25,.36,.46,1],[.07,.12,.16,1],[.65,.28,.06,1],[1,.55,.12,1],[.09,.14,.19,1]])}))
