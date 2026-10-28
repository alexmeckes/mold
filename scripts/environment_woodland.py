"""Woodland beside the verified house; deterministic native vegetation programs."""
import copy
import json
import math
from pathlib import Path
from environment_building_shell import recipe as house_recipe
from environment_courtyard import IDENTITY,target


def ground(x,y):return -.5+.015625*x+.03125*y

def unit(v):
    length=math.sqrt(sum(x*x for x in v))
    return [x/length for x in v]

def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]

def frame_y(tangent,normal):
    y=unit(tangent);x=unit(cross(y,normal));z=cross(x,y)
    return [[x[i],y[i],z[i]] for i in range(3)]

def poses(manifest):
    close=copy.deepcopy(manifest)
    for instance in close['instances']:
        if instance['part'] in {'tree','roots','leaf','grass','fern'}:
            instance['placement']['frame']['translation'][0]-=10
    close['instances']=[i for i in close['instances'] if i['part'] in {'tree','roots','leaf','grass','fern'}]
    close['parts']=[p for p in close['parts'] if p['name'] in {'tree','roots','leaf','grass','fern'}]
    return [('closed',manifest),('vegetation',close)]

def recipe(controls):
    c=copy.deepcopy(controls)
    base=json.loads((Path(__file__).resolve().parents[1]/'docs/examples/building-shell/controls.json').read_text())['baseline']
    house=house_recipe(base);spec=copy.deepcopy(house)
    spec['controls']=c;spec['checks']={'house':house,'vegetation':{},'placements':{}}
    steps=spec['program']['steps'];parts=spec['assembly']['parts'];instances=spec['assembly']['instances']
    tree_z=ground(*c['tree_position'])-.08
    def asset(name,kind,params):
        steps.append(dict(name=name,action=dict(kind=kind,params=copy.deepcopy(params))))
        pivot=-64*(len(parts)+1)
        steps.append(dict(name=name+'_stage',action=dict(kind='edit',target=dict(source=dict(kind='vertices',target=target(name,'faces',1,32768)),entity_kind='vertex',min_count=1,max_count=32768),operation=dict(kind='transform',matrix=IDENTITY,offset=[pivot,0,0]))))
        parts.append(dict(name=name,selection=name+'.faces',pivot=[pivot,0,0],sockets={}))
        spec['checks']['vegetation'][name]=dict(kind=kind,params=copy.deepcopy(params))
    def put(name,label,xyz,rotation=IDENTITY):
        frame=dict(translation=xyz,rotation=rotation)
        instances.append(dict(name=label,part=name,placement=dict(kind='frame',frame=frame)))
        spec['checks']['placements'][label]=dict(part=name,frame=frame)
    asset('tree','branch_network',c['branch_network']);asset('roots','root_flare',c['root_flare'])
    for name in ['tree','roots']:put(name,name,[*c['tree_position'],tree_z])
    asset('leaf','leaf_blade',c['leaf_blade'])
    for arm_index in [1,2]:
        stations=c['branch_network']['arms'][arm_index]['stations'];tip=stations[-1]['center'];prev=stations[-2]['center']
        tangent=unit([tip[0]-prev[0],0,tip[1]-prev[1]])
        normal=[0,1,0];side=cross(tangent,normal)
        for j in range(4):
            a=j*math.pi/2;radial=[math.cos(a)*normal[k]+math.sin(a)*side[k] for k in range(3)]
            direction=unit([tangent[k]+.8*radial[k] for k in range(3)])
            put('leaf',f'leaf_{arm_index}_{j}',[c['tree_position'][0]+tip[0],c['tree_position'][1],tree_z+tip[1]],frame_y(direction,radial))
    asset('fern','frond',c['frond'])
    for i in range(3):
        a=i*2*math.pi/3;elevation=.45
        direction=[math.cos(a)*math.cos(elevation),math.sin(a)*math.cos(elevation),math.sin(elevation)]
        put('fern',f'fern_{i}',[*c['fern_position'],ground(*c['fern_position'])],frame_y(direction,[0,0,1]))
    asset('grass','leaf_blade',c['grass'])
    for i,xy in enumerate(c['grass_positions']):
        for j in range(3):
            a=j*2*math.pi/3;rot=[[math.cos(a),-math.sin(a),0],[math.sin(a),math.cos(a),0],[0,0,1]]
            put('grass',f'grass_{i}_{j}',[*xy,ground(*xy)],rot)
    spec['materials'].update({'6':dict(base_color=[.27,.15,.075,1],metallic=0,roughness=1,double_sided=False),
        '7':dict(base_color=[.2,.48,.1,1],metallic=0,roughness=1,double_sided=True),
        '8':dict(base_color=[.35,.55,.1,1],metallic=0,roughness=1,double_sided=True)})
    return spec
