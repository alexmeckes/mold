#!/usr/bin/env python3
"""Author a curved open shoulder shell with real apertures and reusable routing."""
import json
from pathlib import Path
D=Path(__file__).resolve().parent
I=[[1,0,0],[0,1,0],[0,0,1]]
def save(n,v):(D/n).write_text(json.dumps(v,indent=2)+'\n')
def p(scale=1,offset=0):return dict(parameter='width',scale=scale,offset=offset)
def target(source,entity='face',lo=1,hi=4096):return dict(source=source,entity_kind=entity,min_count=lo,max_count=hi)
def query(q,entity='face',lo=1,hi=4096):return target(dict(kind='query',query=q),entity,lo,hi)
def mat(m,entity='face'):return target(dict(kind='face_vertices' if entity=='vertex' else 'face_edges' if entity=='edge' else 'query',query=dict(kind='material',material=m)),entity)
def out(s,r='faces',entity='face'):return target(dict(kind='output',step=s,role=r),entity)
def edit(n,t,op):return dict(name=n,action=dict(kind='edit',target=t,operation=op))
def game(n,t,e):return edit(n,t,dict(kind='game',edit=e))
def grid(n,size,divisions,origin,material):return dict(name=n,action=dict(kind='game_surface',surface=dict(kind='grid',size=size,divisions=divisions),origin=origin,material=material))
def bounds(lo,hi):return query(dict(kind='face_bounds',min=lo,max=hi,mode='contained'))
def cut(n,t,x0,x1,y0,y1):return edit(n,t,dict(kind='surface_cut',path=[[x0,y0,1],[x1,y0,1],[x1,y1,1],[x0,y1,1]],direction=[0,0,-1],max_distance=2))
steps=[grid('plate_grid',[p(),2.4],[6,4],[0,0,0],0)]
controls=[]
for z in [-.1,.1]:
 for y in [-1.2,1.2]:
  for x in [-1,0,1]:controls.append([p(x*.5) if x else 0,y,z+(.65 if x==0 else 0)])
steps += [edit('arch_plate',mat(0,'vertex'),dict(kind='deform',deformation=dict(kind='lattice',min=[p(-.5),-1.2,-.1],max=[p(.5),1.2,.1],resolution=[3,2,2],control_points=controls,outside='reject'))),game('author_uv1',mat(0),dict(kind='project_uv',projection=dict(kind='planar',origin=[-2,-1.2,0],u=[1,0,0],v=[0,1,0]),channel=1)),game('author_colors',mat(0),dict(kind='set_colors',rgba=[.6,.66,.75,1])),game('paint_upper_band',bounds([-2,.59,-.1],[2,1.21,.8]),dict(kind='set_colors',rgba=[.8,.84,.9,1])),cut('panel_loop',mat(0),-.82,.82,-.74,.74)]
for name,x0,x1,lo,hi in [('right',1.12,1.38,[1.0,-.61,-.1],[2,.61,.8]),('left',-1.38,-1.12,[-2,-.61,-.1],[-1.0,.61,.8])]:
 steps += [cut(f'{name}_vent_loop',bounds(lo,hi),x0,x1,-.42,.42),edit(f'{name}_vent_aperture',out(f'{name}_vent_loop','inside'),dict(kind='delete_faces'))]
steps += [edit('recess_panel',out('panel_loop','inside'),dict(kind='surface_region',inset=.008,depth=dict(parameter='panel_depth',scale=-1))),edit('panel_material',out('recess_panel','cap'),dict(kind='set_material',material=1)),edit('border_material',out('recess_panel','border'),dict(kind='set_material',material=2)),edit('smooth_shell',bounds([-2,-1.21,-.2],[2,1.21,.9]),dict(kind='set_face_shading',shading='smooth')),game('body_part',bounds([-2,-1.21,-.2],[2,1.21,.9]),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0)),grid('trim_grid',[1.3,.12],[4,1],[0,1.02,1],3),game('trim_uv1',mat(3),dict(kind='project_uv',projection=dict(kind='planar',origin=[-1,0,0],u=[1,0,0],v=[0,1,0]),channel=1)),game('trim_colors',mat(3),dict(kind='set_colors',rgba=[1,.55,.18,1])),edit('smooth_conform_trim',mat(3,'vertex'),dict(kind='conform_surface',target_selection='body_part.faces',projection=dict(kind='directional',direction=[0,0,-1]),max_distance=2,offset=.04,miss='reject',normal_policy='interpolated_smooth',ambiguity='reject')),edit('trim_smooth',mat(3),dict(kind='set_face_shading',shading='smooth'))]
def span(points,segments=6,scale=None,twist=None):return dict(control_points=points,segments=segments,scale=scale or [[1,1]]*4,twist=twist or [0]*4)
def sweep(n,profile,spans,material,up=[0,0,1]):return dict(name=n,action=dict(kind='multi_sweep',params=dict(profile=profile,spans=spans,up=up,capped=True,material=material)))
def height(x):return .325*(1-(x/1.6)**2)
def raised(x,y):return [10+x,y,height(x)+.02]
steps.append(sweep('raised_gasket',[[-.018,-.02],[.018,-.02],[.018,.02],[-.018,.02]],[span([raised(-.9,-.8),raised(-.9,-.4),raised(-.9,.8),raised(-.5,.8)]),span([raised(-.5,.8),raised(-.1,.8),raised(.1,.8),raised(.5,.8)]),span([raised(.5,.8),raised(.9,.8),raised(.9,-.4),raised(.9,-.8)])],4))
gasket=steps[-1]['action']['params']['spans'];gasket[0]['control_points'][2][2]=2*gasket[1]['control_points'][0][2]-gasket[1]['control_points'][1][2];gasket[2]['control_points'][1][2]=2*gasket[1]['control_points'][3][2]-gasket[1]['control_points'][2][2]
profile=[[-.05,-.035],[.03,-.04],[.055,-.01],[.04,.04],[-.035,.045],[-.055,.005]]
# End cap planes align with the represented outer source facets at default width.
z=.15234375
dx=.4262*(65/192)
steps.append(sweep('two_span_cable',profile,[span([[p(-1.15/3.2,6),-1.02,z],[p(-1.15/3.2,6-dx),-1.02,p(.4262/3.2,z)],[p(-.5/3.2,6),-1.02,.85],[6,-1.02,.85]],scale=[[1,1],[1.05,.8],[1.1,.9],[1.05,1]],twist=[0,.1,.2,.25]),span([[6,-1.02,.85],[p(.5/3.2,6),-1.02,.85],[p(1.15/3.2,6+dx),-1.02,p(.4262/3.2,z)],[p(1.15/3.2,6),-1.02,z]],scale=[[1.05,1],[1.1,.9],[1,.8],[1,1]],twist=[.25,.2,.1,0])],5,up=[0,1,0]))
for material in [4,5]:
 for channel in [0,1]:steps.append(game(f'route_uv_{material}_{channel}',mat(material),dict(kind='unwrap_disk',channel=channel,padding=.01)))
 steps.append(game(f'route_colors_{material}',mat(material),dict(kind='set_colors',rgba=[.22,.27,.32,1] if material==5 else [.9,.5,.12,1])))
for material in range(6):
 for channel in [0,1]:steps.append(game(f'atlas_{material}_{channel}',mat(material),dict(kind='pack_uv_density',channel=channel,pixels_per_unit=128,texture_size=[2048,2048],padding_pixels=4)))
# Semantic part outputs preserve colors rather than repainting the source.
for material in range(6):steps.append(game(f'part_{material}',mat(material),dict(kind='flatten',origin=[0,0,0],normal=[0,0,1],strength=0)))
save('shoulder-program.json',dict(version=1,parameters=dict(width=dict(value=3.2,min=3.2,max=3.3),panel_depth=dict(value=.02,min=.02,max=.022)),steps=steps))
def frame(t=None):return dict(translation=t or [0,0,0],rotation=I)
save('assembly.json',dict(parts=[dict(name=n,selection=s,pivot=pivot,sockets={}) for n,s,pivot in [('shell_mesh','body_part.faces',[0,0,0]),('trim_mesh','part_3.faces',[0,0,0]),('gasket_mesh','part_4.faces',[10,0,0]),('cable_mesh','part_5.faces',[6,0,0])]],instances=[dict(name=n,part=part,placement=dict(kind='frame',frame=frame())) for n,part in [('shell','shell_mesh'),('trim','trim_mesh'),('gasket','gasket_mesh'),('cable','cable_mesh')]]))
save('export-options.json',dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.5 if i!=5 else .05,roughness=.35 if i!=5 else .7,double_sided=i in[0,1,2,3],alpha_mode='OPAQUE') for i,c in enumerate([[.2,.27,.33,1],[.08,.13,.17,1],[.85,.38,.07,1],[.95,.55,.12,1],[.9,.5,.1,1],[.06,.09,.12,1]])}))
