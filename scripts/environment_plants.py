"""Frozen native composable plants beside the unchanged building-shell house."""
import copy
import json
import math
from pathlib import Path
from environment_building_shell import recipe as house_recipe
from environment_courtyard import IDENTITY,target
from environment_woodland import ground,unit,cross,frame_y

PLANT_PARTS={'tree','shrub','tree_leaf','shrub_leaf','grass','broad_rosette'}


def poses(manifest):
    plants=copy.deepcopy(manifest)
    plants['instances']=[i for i in plants['instances'] if i['part'] in PLANT_PARTS]
    used={i['part'] for i in plants['instances']}
    plants['parts']=[p for p in plants['parts'] if p['name'] in used]
    return [('full',manifest),('plants',plants)]


def scaled_graph(graph,scale):
    result=copy.deepcopy(graph)
    for node in result['nodes']:
        node['position']=[v*scale for v in node['position']];node['radius']*=scale
    for edge in result['edges']:
        for station in edge['stations']:
            station['center']=[v*scale for v in station['center']];station['radius']*=scale
    return result


def scaled_flare(flare,scale):
    result=copy.deepcopy(flare)
    result['origin']=[v*scale for v in result['origin']]
    for key in ['height','trunk_radius','base_radius']:result[key]*=scale
    for lobe in result['lobes']:lobe['reach']*=scale
    return result


def recipe(controls):
    c=copy.deepcopy(controls)
    base=json.loads((Path(__file__).resolve().parents[1]/'docs/examples/building-shell/controls.json').read_text())['baseline']
    house=house_recipe(base);spec=copy.deepcopy(house)
    spec['controls']=c;spec['checks']=dict(house=house,joined={},leaves={},rosettes={},placements={},attachments={})
    steps=spec['program']['steps'];parts=spec['assembly']['parts'];instances=spec['assembly']['instances']
    def add(name,action):steps.append(dict(name=name,action=action))
    def edge_target(step,role):return dict(source=dict(kind='output',step=step,role='edges.'+role),entity_kind='edge',min_count=8,max_count=8)
    def stage(name,selection,faces):
        pivot=-64*(len(parts)+1)
        add(name+'_stage',dict(kind='edit',target=dict(source=dict(kind='vertices',target=faces),entity_kind='vertex',min_count=1,max_count=32768),operation=dict(kind='transform',matrix=IDENTITY,offset=[pivot,0,0])))
        parts.append(dict(name=name,selection=selection,pivot=[pivot,0,0],sockets={}))
    def asset(name,kind,params):
        add(name,dict(kind=kind,params=copy.deepcopy(params)));stage(name,name+'.faces',target(name,'faces',1,32768))
    def put(name,label,xyz,rotation=IDENTITY):
        frame=dict(translation=list(xyz),rotation=copy.deepcopy(rotation))
        instances.append(dict(name=label,part=name,placement=dict(kind='frame',frame=frame)))
        spec['checks']['placements'][label]=dict(part=name,frame=frame)
    def joined(name,scale):
        graph=scaled_graph(c['tree_graph'],scale);flare=scaled_flare(c['tree_flare'],scale)
        radius=flare['trunk_radius'];low=flare['height'];high=.5*scale
        bridge=dict(first_anchor=[0,radius,low],second_anchor=[0,radius,high],anchor_tolerance=1e-5*scale,
                    controls=[[0,0,.3125*scale],[0,0,.4375*scale]],segments=2,bulge_scale=1,twist_radians=0)
        add(name+'_graph',dict(kind='branch_graph',params=graph));add(name+'_flare',dict(kind='root_flare',params=flare))
        add(name+'_bridge',dict(kind='edit',target=edge_target(name+'_flare','collar'),operation=dict(kind='curved_bridge',second=edge_target(name+'_graph','node.root.collar'),**bridge)))
        component=name+'_component'
        add(component,dict(kind='define_component',selection=dict(seed=target(name+'_graph','faces',1,16384),min_count=1,max_count=32768)))
        whole=dict(source=dict(kind='component',name=component),entity_kind='face',min_count=1,max_count=32768)
        stage(name,component,whole)
        spec['checks']['joined'][name]=dict(graph=graph,flare=flare,bridge=bridge,component=component,scale=scale,
             bridge_bounds=[low,high],terminal_names=[n['name'] for n in graph['nodes'] if n['kind']=='terminal' and n['name']!='root'])
        return graph
    tree=joined('tree',1.);shrub=joined('shrub',.25)
    offsets={name:[*c[name+'_position'],ground(*c[name+'_position'])-sink] for name,sink in [('tree',.08),('shrub',.02)]}
    for name in ['tree','shrub']:put(name,name,offsets[name])
    for name in ['tree_leaf','shrub_leaf']:
        asset(name,'shaped_leaf',c[name]);spec['checks']['leaves'][name]=copy.deepcopy(c[name])
    for name,graph,count in [('tree',tree,4),('shrub',shrub,3)]:
        for node in graph['nodes']:
            if node['kind']!='terminal' or node['name']=='root':continue
            edge=next(e for e in graph['edges'] if e['start']==node['name'] or e['end']==node['name'])
            previous=edge['stations'][-2]['center'] if edge['end']==node['name'] else edge['stations'][1]['center']
            tip=node['position'];tangent=unit([a-b for a,b in zip(tip,previous)])
            normal=unit(edge['stations'][-1 if edge['end']==node['name'] else 0]['up']);side=cross(tangent,normal)
            anchor=[a+b for a,b in zip(offsets[name],tip)]
            for j in range(count):
                angle=j*math.tau/count;radial=[math.cos(angle)*normal[k]+math.sin(angle)*side[k] for k in range(3)]
                direction=unit([tangent[k]+.8*radial[k] for k in range(3)])
                label=f'{name}_foliage_{node["name"]}_{j}'
                put(name+'_leaf',label,anchor,frame_y(direction,radial))
                spec['checks']['attachments'][label]=dict(plant=name,terminal=node['name'],local_anchor=list(tip),world_anchor=list(anchor),kind='assembly_contact')
    for name in ['grass','broad_rosette']:
        asset(name,'plant_rosette',c[name]);spec['checks']['rosettes'][name]=copy.deepcopy(c[name])
    for i,xy in enumerate(c['grass_positions']):put('grass',f'grass_{i}',[*xy,ground(*xy)])
    xy=c['broad_position'];put('broad_rosette','broad_rosette',[*xy,ground(*xy)])
    spec['materials'].update({'6':dict(base_color=[.27,.15,.075,1],metallic=0,roughness=1,double_sided=False),
        '7':dict(base_color=[.2,.48,.1,1],metallic=0,roughness=1,double_sided=True),
        '8':dict(base_color=[.35,.55,.1,1],metallic=0,roughness=1,double_sided=True)})
    return spec
