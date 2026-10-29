#!/usr/bin/env python3
"""Editable quad canopy, welded fascia/lip, and variable open gutter."""
import copy
import json
from pathlib import Path

FIXTURE=Path(__file__).resolve().parents[1]/'docs/examples/connected-surfaces/program.json'
IDENTITY=[[1,0,0],[0,1,0],[0,0,1]]
PARTS=['roof','gutter','unrelated']
CHANGED=dict(width=5.,curvature=.5,fascia_drop=.5,lip_width=.3,roof_thickness=.12,gutter_start_width=.35,gutter_end_width=.5,gutter_start_depth=.16,gutter_end_depth=.25)

def scalar(name,scale=1,offset=0):return dict(parameter=name,scale=scale,offset=offset)
def target(step,role,count,kind='face'):return dict(source=dict(kind='output',step=step,role=('edges.'+role if kind=='edge' else role)),entity_kind=kind,min_count=count,max_count=count)
def vertices(t,count):return dict(source=dict(kind='vertices',target=t),entity_kind='vertex',min_count=count,max_count=count)
def union(targets,count):return dict(source=dict(kind='union',targets=targets),entity_kind='face',min_count=count,max_count=count)
def step(name,**action):return dict(name=name,action=action)
def transform(name,t,offset):return step(name,kind='edit',target=t,operation=dict(kind='transform',matrix=IDENTITY,offset=offset))

def fixture():
    defaults=dict(width=4.,curvature=.3,fascia_drop=.4,lip_width=.2,roof_thickness=.1,gutter_start_width=.3,gutter_end_width=.4,gutter_start_depth=.15,gutter_end_depth=.2)
    bounds=dict(width=(3,6),curvature=(0,.7),fascia_drop=(.3,.7),lip_width=(.15,.4),roof_thickness=(.08,.15),gutter_start_width=(.2,.5),gutter_end_width=(.2,.6),gutter_start_depth=(.1,.3),gutter_end_depth=(.1,.3))
    p=dict(version=1,parameters={n:dict(value=v,min=bounds[n][0],max=bounds[n][1]) for n,v in defaults.items()},steps=[]);s=p['steps']
    def rail(sign,offset=0):return [[scalar('width',sign*(.5+.05*i),offset),2*i,0 if i in [0,3] else scalar('curvature')] for i in range(4)]
    for name,points in [('left_rail',rail(-1)),('right_rail',rail(1)),('lip_left',rail(1,.2)),('lip_right',rail(1,.4))]:s.append(step(name,kind='define_path',points=points))
    s.extend([step('roof_section',kind='define_open_section',points=[[u,0] for u in [0,.25,.5,.75,1]]),step('lip_section',kind='define_open_section',points=[[0,0],[1,0]])])
    stations=[[d,d] for d in [0,1.5,3,4.5,6]]
    s.append(step('roof_sheet',kind='two_rail_sweep_resources',left_rail='left_rail',right_rail='right_rail',stations=stations,section='roof_section',topology='quads',material=0))
    s.append(step('lip_sheet',kind='two_rail_sweep_resources',left_rail='lip_left',right_rail='lip_right',stations=stations,section='lip_section',topology='quads',material=0))
    s.append(transform('lip_width',target('lip_sheet','vertices.right',5,'vertex'),[scalar('lip_width',1,-.2),0,0]))
    s.append(transform('lip_drop',vertices(target('lip_sheet','faces',4),10),[0,0,scalar('fascia_drop',-1)]))
    s.append(step('fascia',kind='edit',target=target('roof_sheet','right',4,'edge'),operation=dict(kind='attached_chain_loft',second=target('lip_sheet','left',4,'edge'),params=dict(sections=[],segments_per_span=1))))
    connected=union([target('roof_sheet','faces',16),target('lip_sheet','faces',4),target('fascia','side_faces',4)],24)
    s.append(step('roof',kind='edit',target=connected,operation=dict(kind='quad_shell',thickness=scalar('roof_thickness'),placement='inward',weights=[])))
    # 5 x 7 connected grid: 24 cells, 20 perimeter edges; shell has 68 quads.
    s.append(transform('roof_stage',vertices(target('roof','faces',68),70),[16,0,0]))
    for name,prefix in [('gutter_start','gutter_start'),('gutter_end','gutter_end')]:
        w=scalar(prefix+'_width');left=scalar(prefix+'_width',-.5);right=scalar(prefix+'_width',.5);depth=scalar(prefix+'_depth',-1)
        s.append(step(name,kind='define_open_section',points=[[left,0],[left,depth],[right,depth],[right,0]]))
    s.append(step('gutter',kind='variable_open_sweep_resources',path='left_rail',initial_up=[0,0,1],stations=[dict(section='gutter_start' if i==0 else 'gutter_end',distance=d,rotation_degrees=0) for i,d in enumerate([0,1.5,3,4.5,6])],topology='quads',material=1))
    s.append(transform('gutter_stage',vertices(target('gutter','faces',12),20),[32,0,0]))
    s.extend([step('unrelated_path',kind='define_path',points=[[0,0,0],[1,0,0]]),step('unrelated_section',kind='define_profile',outer=dict(kind='rectangle',center=[0,0],size=[.3,.3]),holes=[]),step('unrelated',kind='sweep_path_resources',path='unrelated_path',profile='unrelated_section',up=[0,0,1],capped=True,material=2)])
    s.append(transform('unrelated_stage',vertices(target('unrelated','faces',10),8),[48,0,0]))
    return p

def recipe(changed=False):
    program=json.loads(FIXTURE.read_text())
    if changed:
        for n,v in CHANGED.items():program['parameters'][n]['value']=v
    c={n:v['value'] for n,v in program['parameters'].items()}
    positions=[[0,0,3],[0,0,2.5],[4,0,.15]]
    parts=[dict(name=n,selection=n+'.faces',pivot=[0,0,0],sockets={}) for n in PARTS]
    instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[pos[0]-16*i,pos[1],pos[2]],rotation=IDENTITY))) for i,(n,pos) in enumerate(zip(PARTS,positions),1)]
    materials={str(i):dict(base_color=color,metallic=.3 if i==1 else 0,roughness=.6,double_sided=i==1) for i,color in enumerate([[.3,.55,.68,1],[.65,.7,.73,1],[.25,.3,.34,1]])}
    return dict(program=program,assembly=dict(parts=parts,instances=instances),materials=materials,controls=c)

if __name__=='__main__':print(json.dumps(fixture(),indent=2))
