"""Frozen hillside entrance: authored grades, excavation, wall and stair primitives."""
import copy
from environment_building import recipe as building
from environment_courtyard import IDENTITY, target


def rectangle(x0, x1, y0, y1):
    return [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]


def triangulate_grid(xs, ys, height):
    """Author explicit SW_NE target triangles; shared corners reuse the same values."""
    grid = [[[x, y, height(i, j, x, y)] for i, x in enumerate(xs)] for j, y in enumerate(ys)]
    triangles = []
    for j in range(len(ys)-1):
        for i in range(len(xs)-1):
            a, b, c, d = grid[j][i], grid[j][i+1], grid[j+1][i+1], grid[j+1][i]
            triangles.extend([[a, b, c], [a, c, d]])
    return triangles


def earthworks(c):
    approach = c['approach']
    y0, y1 = approach['start'][1], approach['end'][1]
    def bed(y):
        t = (y-y0)/(y1-y0)
        return approach['start_height'] + t*(approach['end_height']-approach['start_height']) - approach['thickness']
    path = dict(footprint=rectangle(-1.25, 1.25, -8.75, -4.375),
                transition=rectangle(-1.75, 1.75, -9.25, -4.0),
                target_triangles=triangulate_grid([-1.25, 1.25], [-8.75, -4.375], lambda i,j,x,y: bed(y)),
                max_displacement=c['bounds']['max_displacement'])
    channel = c['channel'];xs,ys=channel['x'],channel['y']
    def channel_height(i,j,x,y):
        rim=channel['rim_height'] if i in (0,len(xs)-1) or j in (0,len(ys)-1) else 0
        return channel['bed_start']+channel['grade']*(y-ys[0])+rim
    drain = dict(footprint=rectangle(xs[0],xs[-1],ys[0],ys[-1]),
                 transition=rectangle(6,8,-5,4.5),
                 target_triangles=triangulate_grid(xs,ys,channel_height),
                 max_displacement=c['bounds']['max_displacement'])
    return path,drain


def corridor(start,end,widths,elevations,profile,thickness):
    return dict(network=dict(nodes=[dict(point=p,width=w,turn=None) for p,w in zip([start,end],widths)],
        edges=[[0,1]],profile=[dict(fraction=f,height=h) for f,h in profile],
        vertical_offset=3,thickness=thickness,junction=None),elevations=elevations)


def recipe(controls):
    c=copy.deepcopy(controls);terrain=c['terrain'];a=c['approach'];stairs=c['stairs'];floor=c['floor_elevation']
    if terrain['size']!=[20,20] or terrain['divisions']!=[16,16] or len(terrain['heights'])!=289:
        raise ValueError('Frozen access workflow requires its 20x20 16x16 heightfield')
    run=stairs['start_landing']+stairs['riser_count']*stairs['tread_depth']+stairs['end_landing']
    if stairs['origin']!=a['end'] or stairs['direction']!=[0,1] or stairs['origin'][1]+run!=-2.25:
        raise ValueError('Frozen entrance endpoints must connect exactly')
    if stairs['start_elevation']!=a['end_height'] or stairs['end_elevation']!=floor:
        raise ValueError('Frozen entrance elevations must connect exactly')
    slope=(a['end_height']-a['start_height'])/(a['end'][1]-a['start'][1])
    if not 0<slope<=c['bounds']['max_approach_grade']:
        raise ValueError('Authored route exceeds its grade bound')
    house=building(dict(width=6,depth=4.5,floor_elevation=floor))
    omitted={'cottage_foundation','cottage_entry_step'}
    for key in ['steps','parts']:
        house[key]=[x for x in house[key] if x['name'] not in omitted]
    house['instances']=[x for x in house['instances'] if x['part'] not in omitted]
    result=dict(program=dict(version=1,parameters={},steps=[]),assembly=dict(parts=[],instances=[]),
                controls=c,materials=house['materials'],checks={})
    steps=result['program']['steps'];parts=result['assembly']['parts'];instances=result['assembly']['instances']
    def edit(name,source,kind,params):
        steps.append(dict(name=name,action=dict(kind='edit',target=source,operation=dict(kind=kind,params=params))))
    def stage(name,faces,pivot,z=0,selection=None):
        steps.append(dict(name=name+'_stage',action=dict(kind='edit',target=dict(
            source=dict(kind='vertices',target=faces),entity_kind='vertex',min_count=1,max_count=32768),
            operation=dict(kind='transform',matrix=IDENTITY,offset=[pivot,0,0]))))
        parts.append(dict(name=name,selection=selection or name+'.faces',pivot=[pivot,0,0],sockets={}))
        instances.append(dict(name=name,part=name,placement=dict(kind='frame',frame=dict(translation=[0,0,z],rotation=IDENTITY))))
    steps.append(dict(name='terrain',action=dict(kind='game_surface',surface=dict(kind='heightfield',**terrain),origin=[0,0,0],material=20)))
    edit('grade',target('terrain','top',512,512),'terrain_grade',c['grade'])
    outline=[[-3.3,-2.25],[3.3,-2.25],[3.6,1.5],[3.1,2.6],[-3.2,2.6],[-3.5,1.4]]
    edit('foundation',target('grade'),'terrain_footprint',dict(footprint=outline,top_plane=[floor,0,0],vertical_offset=3,material=3))
    stage('foundation',target('foundation','faces',1,32768),-192,-3)
    path_earthwork,drain_earthwork=earthworks(c)
    # Absolute corridors use this full XY domain for clipping, independently of height.
    # The wall lies outside both subsequent earthwork transition domains.
    construction_terrain=target('grade','faces',1,2048)
    approach=corridor(a['start'],a['end'],a['widths'],[a['start_height'],a['end_height']],[(-1,0),(0,0),(1,0)],a['thickness'])
    ch=c['channel'];ys=ch['y'];thickness=ch['lining_thickness']
    drain=corridor([7,ys[1]],[7,ys[-2]],[1,1],
        [ch['bed_start']+ch['grade']*(y-ys[0])+thickness for y in [ys[1],ys[-2]]],
        [(-1,ch['rim_height']),(-.5,0),(0,0),(.5,0),(1,ch['rim_height'])],thickness)
    for name,params,material,pivot in [('approach',approach,24,-256),('drain_lining',drain,25,-320)]:
        edit(name,construction_terrain,'terrain_corridor',params)
        steps.append(dict(name=name+'_material',action=dict(kind='edit',target=target(name,'faces',1,32768),operation=dict(kind='set_material',material=material))))
        stage(name,target(name,'faces',1,32768),pivot,-3)
    edit('wall',construction_terrain,'retaining_wall',c['wall'])
    stage('wall',target('wall','faces',1,32768),-384,-3)
    edit('roadbed',target('grade'),'terrain_earthwork',path_earthwork)
    edit('excavation',target('roadbed'),'terrain_earthwork',drain_earthwork)
    # The unchanged bottom seeds the complete body without treating every top
    # face as a terrain-operation input after the final cut.
    steps.append(dict(name='access_terrain',action=dict(kind='define_component',selection=dict(
        seed=target('terrain','bottom',512,512),min_count=1,max_count=20000))))
    # Move the whole live terrain only after its final boundary cuts are complete.
    whole=dict(source=dict(kind='component',name='access_terrain'),entity_kind='face',min_count=1,max_count=20000)
    stage('terrain',whole,-64,selection='access_terrain')
    steps.append(dict(name='stairs',action=dict(kind='stairs',params=stairs)))
    stage('stairs',target('stairs','faces',1,4096),-448)
    steps.extend(house['steps']);parts.extend(house['parts']);instances.extend(house['instances'])
    result['materials'].update({'20':dict(base_color=[.26,.38,.15,1],metallic=0,roughness=.95,double_sided=False),
        '24':dict(base_color=[.67,.55,.38,1],metallic=0,roughness=.92,double_sided=False),
        '25':dict(base_color=[.38,.43,.46,1],metallic=0,roughness=.9,double_sided=False)})
    result['checks']=dict(parts=len(parts),instances=len(instances),steps=len(steps),floor=floor,foundation_outline=outline,
        roadbed=path_earthwork,excavation=drain_earthwork,approach=approach,drain_lining=drain,approach_grade=slope)
    return result
