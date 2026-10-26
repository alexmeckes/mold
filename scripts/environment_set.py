"""Reusable yard parts for the cottage diorama; source geometry stays offstage."""
import math


def recipe():
    steps, parts, instances = [], [], []
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]

    def octagon(w, d, cut):
        x, y = w / 2, d / 2
        return [[-x + cut, -y], [x - cut, -y], [x, -y + cut],
                [x, y - cut], [x - cut, y], [-x + cut, y],
                [-x, y - cut], [-x, -y + cut]]

    def rectangle(w, d):
        return [[-w/2, -d/2], [w/2, -d/2], [w/2, d/2], [-w/2, d/2]]

    def part(name, rings, material):
        name = 'setting_' + name
        origin = [16 * (60 + len(parts)), 0, 0]
        sections = [{'outer': {'kind': 'polygon', 'points': points}, 'holes': [],
                     'origin': [0, 0, z], 'axis_u': [1, 0, 0],
                     'axis_v': [0, 1, 0]} for z, points in rings]
        target = {'source': {'kind': 'output', 'step': name, 'role': 'faces'},
                  'entity_kind': 'face', 'min_count': 2 + len(rings[0][1]) * (len(rings)-1),
                  'max_count': 2 + len(rings[0][1]) * (len(rings)-1)}
        steps.append({'name': name, 'action': {'kind': 'loft', 'sections': sections,
                                              'material': material}})
        steps.append({'name': name + '_stage', 'action': {'kind': 'edit', 'target': {
            'source': {'kind': 'vertices', 'target': target}, 'entity_kind': 'vertex',
            'min_count': len(rings)*len(rings[0][1]),
            'max_count': len(rings)*len(rings[0][1])}, 'operation': {
            'kind': 'transform', 'matrix': identity, 'offset': origin}}})
        parts.append({'name': name, 'selection': name + '.faces', 'pivot': origin})
        return name

    def place(part_name, xyz, angle=0):
        a = math.radians(angle)
        rotation = [[math.cos(a), -math.sin(a), 0],
                    [math.sin(a), math.cos(a), 0], [0, 0, 1]] if angle else identity
        instances.append({'name': part_name + '_' + str(len(instances)), 'part': part_name,
                          'placement': {'kind': 'frame', 'frame': {
                              'translation': xyz, 'rotation': rotation}}})

    soil = part('earth_base', [(-.65, octagon(15.4, 11.4, 1.15)),
                              (-.49, octagon(15.8, 11.8, 1.25)),
                              (-.12, octagon(15.8, 11.8, 1.25))], 20)
    turf = part('turf_cap', [(-.14, octagon(15.8, 11.8, 1.25)),
                             (-.04, octagon(15.75, 11.75, 1.25)),
                             (0, octagon(15.55, 11.55, 1.2))], 21)
    place(soil, [0, 0, 0]); place(turf, [0, 0, 0])
    post = part('fence_post', [(0, rectangle(.18, .20)),
                               (1.05, rectangle(.18, .20)),
                               (1.22, rectangle(.025, .025))], 22)
    rail = part('fence_rail', [(.29, rectangle(1.6, .115)),
                               (.41, rectangle(1.6, .115))], 23)
    # Front sections keep an unobstructed 1.82-unit central gate opening.
    for side in [-1, 1]:
        for x in [1, 2.6, 4.2, 5.8]:
            place(post, [side*x, -4.65, 0])
        for x in [1.8, 3.4, 5.0]:
            for height in [0, .48]:
                place(rail, [side*x, -4.65, height])
        # Two short returns frame the garden without obscuring the house.
        for y in [-3.05, -1.45]:
            place(post, [side*5.8, y, 0])
        for y in [-3.85, -2.25]:
            for height in [0, .48]:
                place(rail, [side*5.8, y, height], 90)
    stone = part('path_stone', [(.015, octagon(.83, .53, .15)),
                                 (.085, octagon(.91, .61, .16)),
                                 (.13, octagon(.80, .51, .14))], 24)
    for x, y, angle in [(0, -5.45, -7), (.06, -4.68, 5),
                         (-.05, -3.91, -4), (.04, -3.14, 7), (0, -2.5, 0)]:
        place(stone, [x, y, 0], angle)
    rock = part('large_rock', [(0, octagon(.9, .68, .21)),
                               (.35, octagon(1.07, .78, .24)),
                               (.64, octagon(.55, .45, .15))], 25)
    pebble = part('small_rock', [(0, octagon(.49, .38, .12)),
                                (.19, octagon(.59, .44, .13)),
                                (.34, octagon(.27, .22, .065))], 26)
    for xyz, a in [([-4.7, 1.25, -.04], 17), ([6.2, 2.4, -.04], -25),
                    ([-6.25, -3.9, -.04], 42)]:
        place(rock, xyz, a)
    for xyz, a in [([-4.05, .9, -.02], 20), ([5.55, 2.6, -.02], -15),
                    ([6.5, 1.85, -.02], 40), ([-6.65, -3.5, -.02], 70),
                    ([2.5, -3.5, -.02], 10)]:
        place(pebble, xyz, a)
    grass = part('grass_blade', [(0, rectangle(.13, .07)),
                                 (.24, rectangle(.09, .055)),
                                 (.49, rectangle(.012, .015))], 27)
    for x, y in [(-4.4, -3.7), (-3.8, 1.4), (5.8, 3), (4.9, -2.7),
                 (-6.4, -.3), (2, -4), (-2, -3.4), (6.5, .3)]:
        for dx, dy, a in [(0, 0, 0), (.15, .03, 47), (-.11, .08, -33)]:
            place(grass, [x+dx, y+dy, -.015], a)
    palette = {20: [.29, .19, .12, 1], 21: [.33, .48, .20, 1],
               22: [.69, .44, .22, 1], 23: [.58, .34, .16, 1],
               24: [.67, .64, .52, 1], 25: [.40, .44, .41, 1],
               26: [.50, .53, .47, 1], 27: [.39, .55, .18, 1]}
    materials = {str(k): {'base_color': v, 'metallic': 0, 'roughness': .92,
                         'double_sided': False} for k, v in palette.items()}
    return {'steps': steps, 'parts': parts, 'instances': instances,
            'materials': materials, 'notes': [
                'Ground top z=0, footprint about 15.8 by 11.8 with clipped corners; underside z=-0.65.',
                'Front fence y=-4.65; gate opening x=-0.91..0.91, aligned to door x=0.',
                'Five stepping stones run along x approximately zero from y=-5.45 to -2.5.',
                'Fence rails intentionally overlap posts; rocks and grass slightly embed in turf.']}
