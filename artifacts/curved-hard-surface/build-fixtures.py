#!/usr/bin/env python3
"""Author a compact editable helmet cage and its separate articulated parts."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def p(scale=1,offset=0):return dict(parameter='width',scale=scale,offset=offset)
def target(source,entity='face',lo=1,hi=4096):return dict(source=source,entity_kind=entity,min_count=lo,max_count=hi)
def query(q,entity='face',lo=1,hi=4096):return target(dict(kind='query',query=q),entity,lo,hi)
def mat(n,entity='face'):return target(dict(kind='face_vertices' if entity=='vertex' else 'face_edges' if entity=='edge' else 'query',query=dict(kind='material',material=n)),entity)
def out(s,r='faces',entity='face',lo=1,hi=4096):return target(dict(kind='output',step=s,role=r),entity,lo,hi)
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
def surface(n,shape,origin,material):return dict(name=n,action=dict(kind='game_surface',surface=shape,origin=origin,material=material))
steps=[dict(name='cage',action=dict(kind='box',size=[p(),1.7,2])),edit('open_head_entry',query(dict(kind='normal',direction=[0,0,-1],min_dot=.999),lo=1,hi=1),dict(kind='delete_faces')),edit('cage_sharpness',mat(0,'edge'),dict(kind='set_edge_attributes',seam=False,crease=dict(parameter='sharpness'))),edit('refine_one',mat(0),dict(kind='subdivide_semi_sharp',decay=.3)),edit('refine_two',mat(0),dict(kind='subdivide_semi_sharp',decay=.3))]
controls=[]
for z in [-1,0,1]:
 for y in [-.85,0,.85]:
  for x in [-1,0,1]:controls.append([p(x*.5) if x else 0,y-(.08 if x==0 and y<0 and z>=0 else 0),z])
steps += [edit('forehead_lattice',mat(0,'vertex'),dict(kind='deform',deformation=dict(kind='lattice',min=[p(-.5),-.85,-1],max=[p(.5),.85,1],resolution=[3,3,3],control_points=controls,outside='reject'))),edit('outer_reference',mat(0),dict(kind='set_material',material=0)),game('eye_region',query(dict(kind='face_bounds',min=[-.8,-2,-.45],max=[.8,-.35,.45],mode='contained'),lo=1,hi=16),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0)),surface('visor_grid',dict(kind='grid',size=[1.45,.75],divisions=[7,4]),[0,0,0],1),edit('visor_position',mat(1,'vertex'),dict(kind='transform',matrix=[[1,0,0],[0,0,-1],[0,1,0]],offset=[0,-1.4,-.05])),edit('visor_wrap',mat(1,'vertex'),dict(kind='conform',target_selection='refine_two.faces',projection=dict(kind='directional',direction=[0,1,0]),max_distance=2,offset=.045,miss='reject')),edit('eye_aperture',out('eye_region'),dict(kind='delete_faces')),game('helmet_wall',mat(0),dict(kind='solidify',thickness=.05,material=0)),edit('shell_reference',mat(0),dict(kind='set_material',material=0)),surface('trim_grid',dict(kind='grid',size=[1.15,.12],divisions=[7,1]),[0,0,0],2),edit('trim_position',mat(2,'vertex'),dict(kind='transform',matrix=[[1,0,0],[0,0,-1],[0,1,0]],offset=[0,-1.5,.56])),edit('raised_trim',mat(2,'vertex'),dict(kind='conform',target_selection='helmet_wall.faces',projection=dict(kind='directional',direction=[0,1,0]),max_distance=2,offset=.055,miss='reject')),surface('hinge_blank',dict(kind='segmented_box',size=[.14,.45,.38],divisions=[1,1,1]),[0,0,0],3),edit('hinge_oblique',mat(3,'vertex'),dict(kind='transform',matrix=[[1,.15,.1],[0,1,.05],[0,0,1]],offset=[0,0,0])),edit('hinge_clear_seams',mat(3,'edge'),dict(kind='set_edge_attributes',seam=False,crease=0)),game('hinge_panel_ref',query(dict(kind='face_bounds',min=[0,-.5,-.3],max=[.3,.5,.3],mode='contained'),lo=1,hi=1),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0)),edit('hinge_local_bevel',mat(3,'edge'),dict(kind='local_bevel',width=.025,segments=3)),edit('hinge_panel_inset',out('hinge_panel_ref',lo=1,hi=1),dict(kind='inset_region',distance=.016)),edit('hinge_panel_recess',out('hinge_panel_inset','inset',lo=1,hi=1),dict(kind='extrude_region',distance=-.012)),edit('panel_finish',out('hinge_panel_recess','cap',lo=1,hi=1),dict(kind='set_material',material=4))]
steps=[step for step in steps if step['name'] not in ['outer_reference','shell_reference']]
clear=next(step for step in steps if step['name']=='hinge_clear_seams');steps.remove(clear);steps.insert(next(i for i,step in enumerate(steps) if step['name']=='hinge_local_bevel'),clear)
for m in [0,1,2]:steps.append(edit(f'smooth_{m}',mat(m),dict(kind='set_face_shading',shading='smooth')))
# Establish positive disk charts, solve LSCM, then shelf-pack at explicit density.
for m in range(5):
 if m in [0,3,4]:steps.append(edit(f'uv_chart_seams_{m}',mat(m,'edge'),dict(kind='set_edge_attributes',seam=True,crease=0)))
 for c in [0,1]:
  steps += [game(f'uv_disk_{c}_{m}',mat(m),dict(kind='unwrap_disk',channel=c,padding=.005)),game(f'uv_conformal_{c}_{m}',mat(m),dict(kind='conformal_uv',channel=c,pins=[dict(face_index=0,corner=0,uv=[.05,.05]),dict(face_index=27,corner=2,uv=[.35,.3])] if m==1 else [])),game(f'uv_density_{c}_{m}',mat(m),dict(kind='pack_uv_density',channel=c,pixels_per_unit=128,texture_size=[2048,2048],padding_pixels=4))]
 steps.append(game(f'part_{m}',mat(m),dict(kind='set_colors',rgba=[1,1,1,1])))
steps=[step for step in steps if step['name'] not in ['uv_conformal_0_3','uv_conformal_1_3']]
steps.append(game('hinge_part',query(dict(kind='face_bounds',min=[-.2,-.3,-.25],max=[.2,.3,.25],mode='contained')),dict(kind='set_colors',rgba=[1,1,1,1])))
save('helmet-program.json',dict(version=1,parameters=dict(width=dict(value=2,min=1.9,max=2.1),sharpness=dict(value=.6,min=.45,max=.75)),steps=steps))
def frame(t=None,r=None):return dict(translation=t or [0,0,0],rotation=r or I)
assembly=dict(parts=[dict(name='shell_mesh',selection='part_0.faces',pivot=[0,0,0],sockets={}),dict(name='visor_mesh',selection='part_1.faces',pivot=[0,-.75,.48],sockets={}),dict(name='trim_mesh',selection='part_2.faces',pivot=[0,0,0],sockets={}),dict(name='hinge_mesh',selection='hinge_part.faces',pivot=[0,0,0],sockets={})],instances=[dict(name='shell',part='shell_mesh',placement=dict(kind='frame',frame=frame())),dict(name='visor',part='visor_mesh',placement=dict(kind='frame',frame=frame([0,-.75,.48]))),dict(name='brow_trim',part='trim_mesh',placement=dict(kind='frame',frame=frame())),dict(name='left_hinge',part='hinge_mesh',placement=dict(kind='frame',frame=frame([-.82,-.75,.48]))),dict(name='right_hinge',part='hinge_mesh',placement=dict(kind='frame',frame=frame([.82,-.75,.48],[[ -1,0,0],[0,-1,0],[0,0,1]])))])
save('assembly.json',assembly)
rig=dict(links=[dict(instance='shell'),dict(instance='visor',parent='shell',joint=dict(name='visor_hinge',kind=dict(kind='hinge',axis=[-1,0,0],pivot=[0,0,0]),min=0,max=1.4,default=0)),dict(instance='brow_trim',parent='shell'),dict(instance='left_hinge',parent='shell'),dict(instance='right_hinge',parent='shell')],clips=[dict(name='visor_open_close',tracks=[dict(joint='visor_hinge',keys=[dict(time=0,value=0),dict(time=.5,value=1.2),dict(time=1,value=0)],interpolation='linear')])],colliders=[])
# Explicit coarse attached bounds, not fitted/decomposed collision geometry.
for name,instance,size,center in [('headform','shell',[1.7,1.4,1.8],[0,0,0]),('visor_proxy','visor',[1.5,.2,.8],[0,-.10,-.53])]:rig['colliders'].append(dict(name=name,instance=instance,shape=dict(kind='box',size=size),frame=frame(center)))
save('rig.json',rig)
