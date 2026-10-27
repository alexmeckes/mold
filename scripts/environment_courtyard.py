"""Frozen graded courtyard with irregular footing and shared-topology terrain networks.

All authored dimensions remain Python binary64 until the native request boundary.
Source staging separates editable parts; the assembly returns them to site coordinates.
"""
import copy
import math
from environment_building import recipe as building

IDENTITY = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
APPROACH = dict(nodes=[dict(point=[-4,-8],width=1,turn=None),
    dict(point=[-1,-8],width=1.2,turn=dict(radius=1.25,segments=8)),
    dict(point=[-1,-4.5],width=1.6,turn=None)],edges=[[0,1],[1,2]],
    profile=[dict(fraction=x,height=0) for x in [-1,0,1]],
    vertical_offset=.3,thickness=.12,junction=None)
DRAINAGE = dict(nodes=[dict(point=[6,0],width=.7,turn=None),
    dict(point=[5.5,-3],width=.7,turn=None),dict(point=[8.5,-3],width=.8,turn=None),
    dict(point=[6,4],width=.8,turn=None)],edges=[[0,1],[0,2],[0,3]],
    profile=[dict(fraction=x,height=z) for x,z in zip([-1,-.6,0,.6,1],[.15,0,0,0,.15])],
    vertical_offset=.2,thickness=.08,junction=dict(radius=1))


def target(step, role='faces', minimum=1, maximum=2048):
    return dict(source=dict(kind='output',step=step,role=role),entity_kind='face',
                min_count=minimum,max_count=maximum)


def recipe(controls):
    c=copy.deepcopy(controls);terrain=c['terrain']
    if terrain['size'] != [20,20] or terrain['divisions'] != [16,16] or terrain['diagonal'] != 'southwest_northeast':
        raise ValueError('Courtyard fixture requires its frozen 20x20,16x16 terrain')
    if len(terrain['heights']) != 289 or not all(isinstance(v,(int,float)) and not isinstance(v,bool) and math.isfinite(v) for v in terrain['heights']):
        raise ValueError('Courtyard fixture requires 289 frozen finite heights')
    floor=c['foundation']['top_plane'][0]
    if c['grade']['plane'][1:] != [0,0] or c['foundation']['top_plane'][1:] != [0,0]:
        raise ValueError('Independent courtyard proof uses horizontal pad and floor planes')
    if abs(floor-c['grade']['plane'][0]-.5)>1e-12:
        raise ValueError('Independent courtyard foundation proof freezes 0.5 vertical separation')
    house=building(dict(width=6,depth=4.5,floor_elevation=floor))
    omitted={'cottage_foundation','cottage_entry_step'}
    house['steps']=[s for s in house['steps'] if s['name'] not in omitted]
    house['parts']=[s for s in house['parts'] if s['name'] not in omitted]
    house['instances']=[s for s in house['instances'] if s['part'] not in omitted]
    result=dict(program=dict(version=1,parameters={},steps=[]),assembly=dict(parts=[],instances=[]),
                materials=copy.deepcopy(house['materials']),controls=c,
                checks=dict(floor=floor,pad_height=c['grade']['plane'][0],approach=copy.deepcopy(APPROACH),
                            drainage=copy.deepcopy(DRAINAGE)))
    steps=result['program']['steps'];parts=result['assembly']['parts'];instances=result['assembly']['instances']
    def put(name,pivot,translation,selection=None):
        parts.append(dict(name=name,selection=selection or name+'.faces',pivot=pivot,sockets={}))
        instances.append(dict(name=name,part=name,placement=dict(kind='frame',frame=dict(translation=translation,rotation=IDENTITY))))
    def stage(name,faces,offset):
        steps.append(dict(name=name+'_stage',action=dict(kind='edit',target=dict(
            source=dict(kind='vertices',target=faces),entity_kind='vertex',min_count=1,max_count=32768),
            operation=dict(kind='transform',matrix=IDENTITY,offset=offset))))
    steps.append(dict(name='terrain',action=dict(kind='game_surface',surface=dict(kind='heightfield',**terrain),origin=[0,0,0],material=20)))
    steps.append(dict(name='grade',action=dict(kind='edit',target=target('terrain','top',512,512),
                      operation=dict(kind='terrain_grade',params=c['grade']))))
    steps.append(dict(name='courtyard_terrain',action=dict(kind='define_component',selection=dict(
        seed=target('grade'),min_count=577,max_count=2624))))
    steps.append(dict(name='courtyard_foundation',action=dict(kind='edit',target=target('grade'),
                      operation=dict(kind='terrain_footprint',params=c['foundation']))))
    stage('courtyard_foundation',target('courtyard_foundation','faces',1,16384),[-192,0,0])
    put('courtyard_foundation',[-192,0,0],[0,0,-3])
    for name,params,material,pivot,lower in [('approach',APPROACH,24,-256,-.2),('drainage',DRAINAGE,25,-320,-.1)]:
        steps.append(dict(name=name,action=dict(kind='edit',target=target('grade'),operation=dict(kind='terrain_network',params=copy.deepcopy(params)))))
        steps.append(dict(name=name+'_material',action=dict(kind='edit',target=target(name,'faces',1,32768),operation=dict(kind='set_material',material=material))))
        stage(name,target(name,'faces',1,32768),[pivot,0,0]);put(name,[pivot,0,0],[0,0,lower])
    terrain_shell=dict(source=dict(kind='union',targets=[target('grade'),target('terrain','bottom',512,512),target('terrain','side',64,64)]),
                       entity_kind='face',min_count=577,max_count=2624)
    stage('terrain',terrain_shell,[-64,0,0]);put('terrain',[-64,0,0],[0,0,0],selection='courtyard_terrain')
    steps.extend(house['steps']);parts.extend(house['parts']);instances.extend(house['instances'])
    result['materials'].update({'20':dict(base_color=[.26,.38,.15,1],metallic=0,roughness=.95,double_sided=False),
        '24':dict(base_color=[.62,.51,.35,1],metallic=0,roughness=.92,double_sided=False),
        '25':dict(base_color=[.33,.40,.45,1],metallic=0,roughness=.9,double_sided=False)})
    result['checks'].update(steps=len(steps),parts=len(parts),instances=len(instances),
        scope='One sampled graded pad, irregular constant-height footing inside pad, sampled rounded approach, and raised connected Y channel; independent assembly parts are not fused.')
    if len(steps)>128:raise ValueError('Native program step budget exceeded')
    return result
