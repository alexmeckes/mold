"""Compose coupled buildings with a planar sloped yard using native operations."""
import copy

from environment_building import recipe as building_recipe
from environment_set import recipe as yard_recipe
from environment_tree import recipe as tree_recipe


def ground(controls, x, y):
    return controls['ground_dx']*x + controls['ground_dy']*y


def recipe(controls=None):
    house = building_recipe(controls)
    controls = house['controls']
    tree, yard = tree_recipe(), yard_recipe()
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    matrix = [[1, 0, 0], [0, 1, 0], [controls['ground_dx'], controls['ground_dy'], 1]]
    # Triangulate before shearing/staging: the authored plane remains unchanged,
    # while no large-coordinate f32 n-gon is required to be exactly planar.
    steps = []
    for step in yard['steps']:
        name = step['name']
        if name in ('setting_earth_base', 'setting_turf_cap'):
            steps.append(step)
            sections = step['action']['sections']
            corners, rings = len(sections[0]['outer']['points']), len(sections)
            faces = 2+corners*(rings-1)
            triangles = 2*(corners-2)+2*corners*(rings-1)
            target = dict(source=dict(kind='output', step=name, role='faces'),
                          entity_kind='face', min_count=faces, max_count=faces)
            steps.append(dict(name=name+'_tri', action=dict(kind='edit', target=target,
                         operation=dict(kind='triangulate_faces'))))
            triangle_target = dict(source=dict(kind='output', step=name+'_tri', role='faces'),
                                   entity_kind='face', min_count=triangles, max_count=triangles)
            vertex_target = dict(source=dict(kind='vertices', target=triangle_target),
                                 entity_kind='vertex', min_count=corners*rings, max_count=corners*rings)
            steps.append(dict(name=name+'_slope', action=dict(kind='edit', target=vertex_target,
                         operation=dict(kind='transform', matrix=matrix, offset=[0, 0, 0]))))
            part = next(p for p in yard['parts'] if p['name'] == name)
            part['selection'] = name+'_tri.faces'
        elif name in ('setting_earth_base_stage', 'setting_turf_cap_stage'):
            step = copy.deepcopy(step)
            step['action']['target'] = copy.deepcopy(vertex_target)
            steps.append(step)
        else:
            steps.append(step)
    yard['steps'] = steps
    # All non-ground yard objects retain vertical orientation and their authored
    # insertion depth relative to the ground at the local placement anchor.
    for instance in yard['instances']:
        if instance['part'] not in ('setting_earth_base', 'setting_turf_cap'):
            p = instance['placement']['frame']['translation']
            p[2] += ground(controls, p[0], p[1])
    for instance in tree['instances']:
        # One rigid tree elevation, so branch/canopy connections are preserved.
        instance['placement']['frame']['translation'][2] += ground(controls, 4.8, 3.8)

    # Replace the original single entry slab with a derived stair flight.
    for key in ('steps', 'parts'):
        house[key] = [v for v in house[key] if v['name'] != 'cottage_entry_step']
    house['instances'] = [v for v in house['instances'] if v['part'] != 'cottage_entry_step']
    floor = house['checks']['floor_elevation']
    first_y, tread, width = -controls['depth']/2-.39, .34, 1.8
    top = floor-.07
    for count in range(1, 13):
        last_y = first_y-(count-1)*tread
        landing = ground(controls, 0, last_y-tread/2)
        rise = (top-landing)/count
        if 0 < rise <= .18:
            break
    else:
        raise ValueError('Site needs more than 12 entry steps at the 0.18m rise bound')
    if last_y-tread/2 < -5.7:
        raise ValueError('Entry flight exceeds this bounded yard; enlarge the site explicitly')
    end_y = last_y-tread/2-.34
    if end_y < -5.45:
        raise ValueError('Entry flight leaves no room for an approach stone in this bounded yard')
    for index in range(count):
        y = first_y-index*tread
        ground_corners = [ground(controls, x, yy) for x in [-width/2, width/2]
                          for yy in [y-tread/2, y+tread/2]]
        lower = min(ground_corners)-.03
        upper = top-index*rise
        if upper <= max(ground_corners):
            raise ValueError('Stair tread intersects the sloped ground')
        name, pivot = f'setting_entry_{index}', [16*(68+index), 0, 0]
        yard['steps'].append(dict(name=name, action=dict(kind='game_surface',
            surface=dict(kind='segmented_box', size=[width,tread,upper-lower], divisions=[1,1,1]),
            origin=[pivot[0],0,(upper-lower)/2], material=24)))
        yard['parts'].append(dict(name=name, selection=name+'.faces', pivot=pivot, sockets={}))
        yard['instances'].append(dict(name=name, part=name, placement=dict(kind='frame',
            frame=dict(translation=[0,y,lower], rotation=identity))))
    # Distribute the approach stones only in front of the lowest tread.
    yard['instances'] = [v for v in yard['instances'] if v['part'] != 'setting_path_stone']
    path_count = max(1, int((end_y+5.45)/.65)+1)
    for index in range(path_count):
        y = -5.45+(end_y+5.45)*index/max(1,path_count-1)
        yard['instances'].append(dict(name=f'setting_approach_{index}', part='setting_path_stone',
            placement=dict(kind='frame', frame=dict(translation=[0,y,ground(controls,0,y)],rotation=identity))))

    spec = dict(program=dict(version=1, parameters={}, steps=[]), assembly=dict(parts=[],instances=[]),
                materials={}, controls=controls, checks=copy.deepcopy(house['checks']))
    for item in (tree, yard, house):
        spec['program']['steps'].extend(item['steps'])
        for key in ('parts','instances'):
            spec['assembly'][key].extend(item[key])
        spec['materials'].update(item['materials'])
    spec['checks']['stairs'] = dict(count=count, rise=rise, tread=tread, first_y=first_y,
                                    top=top, landing=landing)
    spec['checks']['tree_base'] = [4.8,3.8,ground(controls,4.8,3.8)]
    spec['checks']['expected_part_count'] = len(spec['assembly']['parts'])
    spec['checks']['expected_instance_count'] = len(spec['assembly']['instances'])
    spec['checks']['source_local_bounds'].pop('cottage_entry_step')
    return spec


def move_tree(spec, x, y):
    """Return a new placement manifest, preserving every tree-local connection."""
    result = copy.deepcopy(spec['assembly'])
    base = spec['checks']['tree_base']
    shift = [x-base[0], y-base[1], ground(spec['controls'],x,y)-base[2]]
    for instance in result['instances']:
        if instance['name'].startswith('tree_'):
            p = instance['placement']['frame']['translation']
            instance['placement']['frame']['translation'] = [a+b for a,b in zip(p,shift)]
    return result


def tree_pairs(assembly):
    trees = [i['name'] for i in assembly['instances'] if i['name'].startswith('tree_')]
    # Roof slopes and wall shell: all 18 tree pieces against 5 shell pieces.
    shell = [i['name'] for i in assembly['instances'] if i['part'] in
             ('cottage_roof_slope','cottage_side_wall','cottage_back_wall')]
    return [dict(first=a, second=b, minimum_clearance=.05) for a in trees for b in shell]


def door_pairs(assembly):
    frame = [i['name'] for i in assembly['instances'] if i['name'] != 'cottage_door'
             and i['name'].startswith('cottage_')]
    return [dict(first='cottage_door', second=b, minimum_clearance=.005) for b in frame]
