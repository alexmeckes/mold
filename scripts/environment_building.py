"""Coupled cottage authoring, emitting existing native program/assembly inputs.

Metres, Z up, front -Y. wall_height is measured above the level floor;
window_spacing is center-to-center. Arithmetic remains Python binary64.
"""
from __future__ import annotations

from dataclasses import asdict, dataclass
import argparse
import json
import math


@dataclass(frozen=True)
class Controls:
    width: float = 6.0
    depth: float = 4.5
    wall_height: float = 2.76
    roof_pitch: float = .5
    window_width: float = 1.2
    window_spacing: float = 3.6
    ground_dx: float = 0.0
    ground_dy: float = 0.0
    floor_elevation: float | None = None


def controls_schema():
    ranges = dict(width=(4, 10), depth=(3, 8), wall_height=(2.4, 5),
                  roof_pitch=(.2, 1.2), window_width=(.6, 2),
                  window_spacing=(2, 8), ground_dx=(-.2, .2), ground_dy=(-.2, .2))
    properties = {k: dict(type='number', minimum=lo, maximum=hi,
                         default=getattr(Controls(), k)) for k, (lo, hi) in ranges.items()}
    properties['floor_elevation'] = dict(type=['number', 'null'], maximum=20, default=None,
        description='Level floor Z; null derives max ground at foundation corners + 0.24. Explicit values must meet that minimum.')
    properties['wall_height']['description'] = 'Wall height above level floor.'
    properties['window_spacing']['description'] = 'Distance between the two front-window centers.'
    return dict(type='object', additionalProperties=False, properties=properties,
        description='Finite metre controls; cross-field opening/trim clearances are also validated by Controls recipe.')


def _controls(controls, overrides):
    if controls is not None and not isinstance(controls, (Controls, dict)):
        raise ValueError('controls must be an object or Controls instance')
    values = asdict(controls) if isinstance(controls, Controls) else dict(controls or {})
    values.update(overrides)
    unknown = values.keys() - controls_schema()['properties'].keys()
    if unknown:
        raise ValueError('Unknown controls: ' + ', '.join(sorted(unknown)))
    c = Controls(**values)
    for k, v in asdict(c).items():
        if k == 'floor_elevation' and v is None:
            continue
        if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v):
            raise ValueError(k + ' must be a finite number')
        p = controls_schema()['properties'][k]
        if ('minimum' in p and v < p['minimum']) or ('maximum' in p and v > p['maximum']):
            raise ValueError(k + ' is outside its bounded authoring range')
    center, half = c.window_spacing / 2, c.window_width / 2
    if center - half < .85 or c.width / 2 - center - half < .25:
        raise ValueError('Window openings require >=0.20m door-pier and >=0.25m outer-pier clearance')
    minimum = abs(c.ground_dx) * (c.width + .25) / 2 + abs(c.ground_dy) * (c.depth + .25) / 2 + .24
    if c.floor_elevation is not None and c.floor_elevation < minimum:
        raise ValueError('floor_elevation must be >= maximum foundation-corner ground + 0.24')
    return c, minimum if c.floor_elevation is None else c.floor_elevation


def recipe(controls=None, **overrides):
    c, floor = _controls(controls, overrides)
    w, d, h, pitch = c.width, c.depth, c.wall_height, c.roof_pitch
    top, ridge_z = floor + h, floor + h + w / 2 * pitch
    window_bottom, opening_top = floor + h * (.91 / 2.76), floor + h * (1.96 / 2.76)
    opening_height = opening_top - window_bottom
    steps, parts, instances = [], [], []
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    source_bounds = {}

    def part(name, size, material, kind='segmented_box', local=(0, 0, 0)):
        name = 'cottage_' + name
        pivot = [16 * len(parts), 0, 0]
        surface = dict(kind=kind, size=list(size))
        if kind == 'segmented_box':
            surface['divisions'] = [1, 1, 1]
        steps.append(dict(name=name, action=dict(kind='game_surface', surface=surface,
            origin=[pivot[i] + local[i] for i in range(3)], material=material)))
        parts.append(dict(name=name, selection=name + '.faces', pivot=pivot, sockets={}))
        source_bounds[name] = [[local[i] - size[i]/2 for i in range(3)],
                               [local[i] + size[i]/2 for i in range(3)]]
        return name

    def put(name, xyz, label=None, rotation=None):
        instances.append(dict(name=label or name + '_' + str(len(instances)), part=name,
            placement=dict(kind='frame', frame=dict(translation=list(xyz), rotation=rotation or identity))))

    def ry(a):
        return [[math.cos(a), 0, math.sin(a)], [0, 1, 0], [-math.sin(a), 0, math.cos(a)]]

    def rz(a):
        return [[math.cos(a), -math.sin(a), 0], [math.sin(a), math.cos(a), 0], [0, 0, 1]]

    # Orthonormal charts reconstruct the exact sloped plane; profile coordinates
    # include its stretch, rather than using invalid non-unit profile axes.
    dx, dy = c.ground_dx, c.ground_dy
    un = math.sqrt(1 + dx*dx)
    u = [1/un, 0, dx/un]
    normal_len = math.sqrt(1 + dx*dx + dy*dy)
    normal = [-dx/normal_len, -dy/normal_len, 1/normal_len]
    v = [normal[1]*u[2], normal[2]*u[0]-normal[0]*u[2], -normal[1]*u[0]]
    corners = [[x, y, dx*x+dy*y] for x, y in [(-(w+.25)/2, -(d+.25)/2),
        ((w+.25)/2, -(d+.25)/2), ((w+.25)/2, (d+.25)/2), (-(w+.25)/2, (d+.25)/2)]]
    bottom = [[sum(p[i]*a[i] for i in range(3)) for a in [u, v]] for p in corners]
    upper = [[p[0], p[1]] for p in corners]
    name = 'cottage_foundation'
    sections = [dict(outer=dict(kind='polygon', points=points), holes=[], origin=origin,
                     axis_u=au, axis_v=av) for points, origin, au, av in
                [(bottom, [0, 0, 0], u, v), (upper, [0, 0, floor], [1, 0, 0], [0, 1, 0])]]
    steps.append(dict(name=name, action=dict(kind='loft', sections=sections, material=3)))
    parts.append(dict(name=name, selection=name+'.faces', pivot=[0, 0, 0], sockets={}))
    source_bounds[name] = [[-(w+.25)/2, -(d+.25)/2, min(p[2] for p in corners)],
                            [(w+.25)/2, (d+.25)/2, floor]]
    put(name, [0, 0, 0])
    side = part('side_wall', [.24, d, h], 0)
    for x in [-(w-.24)/2, (w-.24)/2]: put(side, [x, 0, floor+h/2])
    back = part('back_wall', [w-.48, .24, h], 0)
    put(back, [0, (d-.24)/2, floor+h/2])
    front_y = -(d-.24)/2
    lower = part('front_lower', [(w-1.3)/2, .24, window_bottom-floor], 0)
    for sign in [-1, 1]: put(lower, [sign*(w+1.3)/4, front_y, (floor+window_bottom)/2])
    center, half = c.window_spacing/2, c.window_width/2
    outer_width, inner_width = w/2-center-half, center-half-.65
    outer = part('outer_pier', [outer_width, .24, opening_height], 0)
    inner = part('inner_pier', [inner_width, .24, opening_height], 0)
    for sign in [-1, 1]:
        put(outer, [sign*(w/2-outer_width/2), front_y, (window_bottom+opening_top)/2])
        put(inner, [sign*(.65+inner_width/2), front_y, (window_bottom+opening_top)/2])
    lintel = part('front_lintel', [w, .24, top-opening_top], 0)
    put(lintel, [0, front_y, (top+opening_top)/2])
    door_h = opening_top-floor-.08
    door = part('door_leaf', [1.14, .12, door_h], 4, local=(.57, 0, door_h/2))
    hinge = [-.57, front_y-.04, floor+.04]
    put(door, hinge, 'cottage_door')
    jamb = part('door_jamb', [.1, .34, opening_top-floor+.09], 1)
    for x in [-.7, .7]: put(jamb, [x, front_y-.06, (floor+opening_top+.09)/2])
    header = part('door_header', [1.5, .34, .14], 1)
    put(header, [0, front_y-.06, opening_top+.05])
    sill = part('window_sill', [c.window_width+.2, .46, .12], 1)
    vertical = part('window_vertical', [.08, .15, opening_height], 1)
    horizontal = part('window_horizontal', [c.window_width, .15, .08], 1)
    pane = part('window_pane', [c.window_width-.08, .035, opening_height-.08], 5)
    for x in [-center, center]:
        put(sill, [x, -d/2, window_bottom-.01])
        put(pane, [x, front_y+.01, (window_bottom+opening_top)/2])
        for offset in [-half, 0, half]: put(vertical, [x+offset, -d/2-.03, (window_bottom+opening_top)/2])
        for z in [window_bottom, (window_bottom+opening_top)/2, opening_top]: put(horizontal, [x, -d/2-.03, z])
    upright = part('timber_upright', [.16, .18, h], 1)
    for x in [-(w/2-.11), w/2-.11]:
        for y in [-d/2-.02, d/2+.02]: put(upright, [x, y, floor+h/2])
    tie = part('timber_tie', [w+.2, .2, .17], 1)
    for y in [-d/2-.03, d/2+.03]:
        put(tie, [0, y, top-.06])
        if y > 0: put(tie, [0, y, floor+.1])
    lower_tie = part('front_lower_tie', [(w-1.5)/2, .2, .17], 1)
    for sign in [-1, 1]: put(lower_tie, [sign*(w+1.5)/4, -d/2-.03, floor+.1])
    rise = w/2*pitch
    gable = part('gable_half', [.24, w/2, rise], 0, kind='wedge')
    for y in [front_y, -front_y]:
        for sign in [-1, 1]: put(gable, [sign*w/4, y, top+rise/2], rotation=rz(sign*math.pi/2))
    run = w/2+.35
    slope_len, angle = math.hypot(run, run*pitch), math.atan(pitch)
    roof = part('roof_slope', [slope_len, d+.75, .16], 2)
    for sign in [-1, 1]: put(roof, [sign*run/2, 0, ridge_z-run/2*pitch], rotation=ry(sign*angle))
    ridge = part('ridge_cap', [.28, d+.85, .2], 6)
    put(ridge, [0, 0, ridge_z+.07])
    course = part('tile_course', [.065, d+.74, .045], 6)
    for sign in [-1, 1]:
        for n in range(1, 7):
            x = n*w/2*(.98/6)
            put(course, [sign*x, 0, ridge_z-x*pitch+.105], rotation=ry(sign*angle))
    fascia = part('roof_fascia', [slope_len+.15, .16, .22], 1)
    for sign in [-1, 1]:
        for y in [-(d/2+.39), d/2+.39]: put(fascia, [sign*run/2, y, ridge_z-run/2*pitch-.04], rotation=ry(sign*angle))
    chimney_x, chimney_y = w*(1.55/6), d*.2
    chimney_top = ridge_z+.325
    chimney_bottom = ridge_z-chimney_x*pitch-.25
    chimney_height = chimney_top-chimney_bottom
    chimney = part('chimney', [.6, .65, chimney_height], 7)
    put(chimney, [chimney_x, chimney_y, (chimney_top+chimney_bottom)/2])
    cap = part('chimney_cap', [.78, .83, .16], 3)
    put(cap, [chimney_x, chimney_y, chimney_top+.055])
    dark = part('chimney_opening', [.43, .48, .025], 8)
    put(dark, [chimney_x, chimney_y, chimney_top+.146])
    step = part('entry_step', [1.8, .75, .17], 3)
    put(step, [0, -d/2-.39, floor-.155])
    colors = [[.88,.77,.56,1],[.20,.095,.045,1],[.58,.17,.075,1],[.36,.38,.34,1],
              [.16,.31,.24,1],[.18,.40,.48,1],[.75,.29,.12,1],[.45,.25,.16,1],
              [.06,.055,.045,1],[.8,.61,.22,1]]
    checks = dict(door_instance='cottage_door', door_hinge=hinge, door_size=[1.14,.12,door_h],
        door_local_bounds=[[0,-.06,0],[1.14,.06,door_h]], door_clearance=.04,
        door_aperture=[[-.65,-d/2,floor],[.65,-d/2+.24,opening_top]],
        window_apertures=[[[x-half,-d/2,window_bottom],[x+half,-d/2+.24,opening_top]] for x in [-center,center]],
        footprint=[[-w/2,-d/2,floor],[w/2,d/2,top]], floor_elevation=floor,
        foundation_ground_corners=corners, foundation_top_corners=[[p[0],p[1],floor] for p in corners],
        roof_pitch=pitch, roof_ridge_z=ridge_z, source_local_bounds=source_bounds,
        expected_part_count=len(parts), expected_instance_count=len(instances))
    return dict(steps=steps, parts=parts, instances=instances, controls=asdict(c),
        controls_schema=controls_schema(), checks=checks,
        materials={str(k): dict(base_color=v, metallic=0, roughness=.85, double_sided=False) for k,v in enumerate(colors)},
        notes=['Native existing-operation recipe; not a new Rust building operation.',
               'Level floor; foundation underside matches z=ground_dx*x+ground_dy*y.',
               'Wall height is above floor; window spacing is center-to-center.',
               'Cottage slots 0..39; construct tree and yard before cottage.'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--schema', action='store_true', help='Print JSON control schema')
    parser.add_argument('--controls', default='{}', help='JSON object of controls')
    args = parser.parse_args()
    print(json.dumps(controls_schema() if args.schema else recipe(json.loads(args.controls)), indent=2))
