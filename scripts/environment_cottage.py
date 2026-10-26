"""Editable cottage kit in metres, assembled from disjoint staged source parts."""
import math


def recipe():
    steps, parts, instances = [], [], []
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]

    def part(name, size, material, kind='segmented_box', local=(0, 0, 0)):
        name = 'cottage_' + name
        pivot = [16 * len(parts), 0, 0]
        surface = dict(kind=kind, size=list(size))
        if kind == 'segmented_box':
            surface['divisions'] = [1, 1, 1]
        steps.append(dict(name=name, action=dict(kind='game_surface', surface=surface,
                     origin=[pivot[i] + local[i] for i in range(3)], material=material)))
        parts.append(dict(name=name, selection=name + '.faces', pivot=pivot, sockets={}))
        return name

    def put(part_name, xyz, name=None, rotation=None):
        instances.append(dict(name=name or part_name + '_' + str(len(instances)),
                         part=part_name, placement=dict(kind='frame', frame=dict(
                         translation=list(xyz), rotation=rotation or identity))))

    def ry(a):
        c, s = math.cos(a), math.sin(a)
        return [[c, 0, s], [0, 1, 0], [-s, 0, c]]

    def rz(a):
        c, s = math.cos(a), math.sin(a)
        return [[c, -s, 0], [s, c, 0], [0, 0, 1]]

    foundation = part('foundation', [6.25, 4.75, .24], 3)
    put(foundation, [0, 0, .12])
    side = part('side_wall', [.24, 4.5, 2.76], 0)
    for x in [-2.88, 2.88]:
        put(side, [x, 0, 1.62])
    back = part('back_wall', [5.52, .24, 2.76], 0)
    put(back, [0, 2.13, 1.62])
    lower = part('front_lower', [2.35, .24, .91], 0)
    for x in [-1.825, 1.825]:
        put(lower, [x, -2.13, .695])
    outer = part('outer_pier', [.6, .24, 1.05], 0)
    inner = part('inner_pier', [.55, .24, 1.05], 0)
    for x in [-2.7, 2.7]:
        put(outer, [x, -2.13, 1.675])
    for x in [-.925, .925]:
        put(inner, [x, -2.13, 1.675])
    lintel = part('front_lintel', [6, .24, .8], 0)
    put(lintel, [0, -2.13, 2.6])
    # Door aperture x +/- .65, z .24..2.2. The slab's pivot is its left hinge.
    door = part('door_leaf', [1.22, .12, 1.88], 4, local=(.61, 0, .94))
    put(door, [-.61, -2.17, .28], 'cottage_door')
    post = part('door_jamb', [.1, .34, 2.05], 1)
    for x in [-.7, .7]:
        put(post, [x, -2.19, 1.265])
    head = part('door_header', [1.5, .34, .14], 1)
    put(head, [0, -2.19, 2.25])
    sill = part('window_sill', [1.4, .46, .12], 1)
    frame_v = part('window_vertical', [.08, .15, 1.05], 1)
    frame_h = part('window_horizontal', [1.2, .15, .08], 1)
    glass = part('window_pane', [1.12, .035, .97], 5)
    for x in [-1.8, 1.8]:
        put(sill, [x, -2.25, 1.14])
        put(glass, [x, -2.12, 1.675])
        for dx in [-.6, 0, .6]:
            put(frame_v, [x + dx, -2.28, 1.675])
        for z in [1.15, 1.675, 2.2]:
            put(frame_h, [x, -2.28, z])
    upright = part('timber_upright', [.16, .18, 2.76], 1)
    for x in [-2.89, 2.89]:
        for y in [-2.27, 2.27]:
            put(upright, [x, y, 1.62])
    tie = part('timber_tie', [6.2, .2, .17], 1)
    for y in [-2.28, 2.28]:
        put(tie, [0, y, 2.94])
        if y > 0:
            put(tie, [0, y, .34])
    lower_tie = part('front_lower_tie', [2.25, .2, .17], 1)
    for x in [-1.875, 1.875]:
        put(lower_tie, [x, -2.28, .34])
    # Two triangular ramps form each real closed triangular gable.
    gable = part('gable_half', [.24, 3, 1.5], 0, kind='wedge')
    for y in [-2.13, 2.13]:
        put(gable, [-1.5, y, 3.75], rotation=rz(-math.pi / 2))
        put(gable, [1.5, y, 3.75], rotation=rz(math.pi / 2))
    angle = math.atan2(1.5, 3)
    slope_len = math.hypot(3.35, 1.675)
    roof = part('roof_slope', [slope_len, 5.25, .16], 2)
    for sign in [-1, 1]:
        put(roof, [sign * 1.675, 0, 3.6625], rotation=ry(sign * angle))
    ridge = part('ridge_cap', [.28, 5.35, .2], 6)
    put(ridge, [0, 0, 4.57])
    course = part('tile_course', [.065, 5.24, .045], 6)
    for sign in [-1, 1]:
        for n in range(1, 7):
            x = n * .49
            put(course, [sign * x, 0, 4.5 - x * 1.5 / 3 + .105],
                rotation=ry(sign * angle))
    fascia = part('roof_fascia', [slope_len + .15, .16, .22], 1)
    for sign in [-1, 1]:
        for y in [-2.64, 2.64]:
            put(fascia, [sign * 1.675, y, 3.6225], rotation=ry(sign * angle))
    chimney = part('chimney', [.6, .65, 1.35], 7)
    put(chimney, [1.55, .9, 4.15])
    chimney_cap = part('chimney_cap', [.78, .83, .16], 3)
    put(chimney_cap, [1.55, .9, 4.88])
    chimney_dark = part('chimney_opening', [.43, .48, .025], 8)
    put(chimney_dark, [1.55, .9, 4.971])
    step = part('entry_step', [1.8, .75, .17], 3)
    put(step, [0, -2.64, .085])
    colors = {
        0: [.88, .77, .56, 1], 1: [.20, .095, .045, 1],
        2: [.58, .17, .075, 1], 3: [.36, .38, .34, 1],
        4: [.16, .31, .24, 1], 5: [.18, .40, .48, 1],
        6: [.75, .29, .12, 1], 7: [.45, .25, .16, 1],
        8: [.06, .055, .045, 1], 9: [.8, .61, .22, 1],
    }
    return dict(steps=steps, parts=parts, instances=instances,
                checks=dict(door_instance='cottage_door',
                            door_hinge=[-.61, -2.17, .28],
                            door_size=[1.22, .12, 1.88],
                            door_local_bounds=[[0, -.06, 0], [1.22, .06, 1.88]],
                            door_aperture=[[-.65, -2.25, .24], [.65, -2.01, 2.2]],
                            door_clearance=.04,
                            window_apertures=[[[x-.6, -2.25, 1.15], [x+.6, -2.01, 2.2]]
                                              for x in [-1.8, 1.8]],
                            footprint=[[-3, -2.25, 0], [3, 2.25, 3]],
                            expected_part_count=len(parts),
                            expected_instance_count=len(instances)),
                materials={str(k): dict(base_color=v, metallic=0, roughness=.85,
                                       double_sided=False) for k, v in colors.items()},
                notes=['Metres; Z up, front -Y. Wall footprint 6 x 4.5.',
                       'Door aperture x[-.65,.65], z[.24,2.2]; left hinge [-.61,-2.17,.28].',
                       'Door instance cottage_door rotates about local Z; positive angles swing inward.',
                       'Source parts occupy independent 16m staging slots. Assembly overlaps are intentional.'])
