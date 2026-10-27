"""Bounded stylized tree controls composed from existing native capped sweeps.

Z up, metres; source meshes are built locally before their staging transform.
Assembly junctions overlap and are not fused botanical solids.
"""
from dataclasses import asdict, dataclass
import argparse
import json
import math
import random
import re


@dataclass(frozen=True)
class Controls:
    height: float = 5.4
    trunk_taper: float = .2
    branch_spread: float = 1.5
    crown_width: float = 1.05
    crown_height: float = .85
    seed: int = 0


def controls_schema():
    ranges = dict(height=(3.5, 8), trunk_taper=(.12, .5), branch_spread=(.7, 2.4),
                  crown_width=(.65, 1.6), crown_height=(.55, 1.3), seed=(0, 2147483647))
    return dict(type='object', additionalProperties=False, properties={
        k: dict(type='integer' if k == 'seed' else 'number', minimum=a, maximum=b,
                default=getattr(Controls(), k)) for k, (a, b) in ranges.items()})


def recipe(controls=None, *, namespace='tree', source_slot=40, base=(0, 0, 0), **overrides):
    if controls is not None and not isinstance(controls, (Controls, dict)):
        raise ValueError('controls must be an object or Controls instance')
    values = asdict(controls) if isinstance(controls, Controls) else dict(controls or {})
    values.update(overrides)
    unknown = values.keys() - controls_schema()['properties'].keys()
    if unknown: raise ValueError('Unknown controls: ' + ', '.join(sorted(unknown)))
    c = Controls(**values)
    for k, v in asdict(c).items():
        p = controls_schema()['properties'][k]
        if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v):
            raise ValueError(k + ' must be finite')
        if k == 'seed' and not isinstance(v, int): raise ValueError('seed must be an integer')
        if not p['minimum'] <= v <= p['maximum']: raise ValueError(k + ' outside bounded range')
    if not isinstance(namespace, str) or not re.fullmatch(r'[A-Za-z][A-Za-z0-9_]*', namespace):
        raise ValueError('namespace must be an identifier')
    if isinstance(source_slot, bool) or not isinstance(source_slot, int) or not 0 <= source_slot <= 10000:
        raise ValueError('source_slot must be an integer in [0,10000]')
    if not isinstance(base, (tuple, list)) or len(base) != 3 or any(
        isinstance(v, bool) or not isinstance(v, (int,float)) or not math.isfinite(v) or abs(v)>10000 for v in base):
        raise ValueError('base must have three finite bounded coordinates')
    steps, parts, instances = [], [], []
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    def source(name, controls, scales, material, sides=8, segments=8):
        name = namespace + '_' + name
        pivot = [16 * (source_slot + len(parts)), 0, 0]
        points = controls
        profile = [[math.cos(2 * math.pi * i / sides),
                    math.sin(2 * math.pi * i / sides)] for i in range(sides)]
        steps.append(dict(name=name, action=dict(kind='multi_sweep', params=dict(
            profile=profile, spans=[dict(control_points=points, segments=segments,
            scale=[[s, s] if isinstance(s, (float, int)) else s for s in scales],
            twist=[0, 0, 0, 0])], up=[1, 0, 0], capped=True, material=material))))
        steps.append(dict(name=name + '_tri', action=dict(kind='edit',
            target=dict(source=dict(kind='output', step=name, role='faces'),
                entity_kind='face', min_count=sides * segments + 2, max_count=sides * segments + 2),
            operation=dict(kind='triangulate_faces'))))
        triangle_count = 2 * sides * segments + 2 * (sides - 2)
        steps.append(dict(name=name + '_stage', action=dict(kind='edit',
            target=dict(source=dict(kind='vertices', target=dict(
                source=dict(kind='output', step=name + '_tri', role='faces'), entity_kind='face',
                min_count=triangle_count, max_count=triangle_count)),
                entity_kind='vertex', min_count=sides * (segments + 1),
                max_count=sides * (segments + 1)),
            operation=dict(kind='transform', matrix=identity, offset=pivot))))
        parts.append(dict(name=name, selection=name + '_tri.faces', pivot=pivot, sockets={}))
        return name

    def instance(part, label, offset=(0, 0, 0), angle=0):
        cs, sn = math.cos(angle), math.sin(angle)
        instances.append(dict(name=namespace + '_' + label, part=part,
            placement=dict(kind='frame', frame=dict(translation=[base[j]+offset[j] for j in range(3)],
                rotation=[[cs,-sn,0],[sn,cs,0],[0,0,1]]))))

    rng = random.Random(c.seed)
    h, spread, cw, ch = c.height, c.branch_spread, c.crown_width, c.crown_height
    lean = [rng.uniform(-.1,.1)*h, rng.uniform(-.07,.07)*h]
    trunk_points = [[0,0,0], [lean[0]*.2,lean[1]*.2,h*.24],
                    [lean[0]*.65,lean[1]*.65,h*.48], [lean[0],lean[1],h-ch*1.3]]
    radius = h*.061
    trunk = source('trunk', trunk_points, [radius, radius*.85, radius*.6, radius*c.trunk_taper], 10)
    instance(trunk, 'trunk_main')
    crown_sites = [[lean[0],lean[1],h-ch]]
    junctions = []
    for i in range(3):
        t = .45 + i*.07
        attach = [sum(trunk_points[j][a]*[ (1-t)**3, 3*(1-t)**2*t, 3*(1-t)*t*t, t**3][j]
                      for j in range(4)) for a in range(3)]
        angle = i*math.tau/3 + rng.uniform(-.18,.18)
        reach = spread*rng.uniform(.88,1.08)
        end = [lean[0]+math.cos(angle)*reach, lean[1]+math.sin(angle)*reach, h-ch*1.65-i*.08*h]
        points = [attach, [attach[0],attach[1],attach[2]+h*.13],
                  [end[0]*.8,end[1]*.8,end[2]-h*.12], end]
        limb = source('branch_'+str(i), points, [radius*.52,radius*.42,radius*.24,radius*.07], 11)
        instance(limb, 'branch_'+str(i)+'_main')
        crown_sites.append([end[0],end[1],end[2]+ch*.35])
        junctions.append(dict(trunk_attachment=attach, branch_start=points[0], branch_tip=end,
                              crown_center=crown_sites[-1]))
    root = source('root', [[0,0,.17],[.28,0,.12],[.55,0,.04],[.8,0,0]], [.17,.13,.07,.015],10,segments=5)
    support = []
    for i in range(4):
        a = .15+i*math.pi/2
        instance(root,'root_'+str(i),angle=a)
        support.append([.8*math.cos(a),.8*math.sin(a),0])
    crowns = []
    for i, factor in enumerate([1,.83,.72]):
        crowns.append(source('crown_'+str(i), [[0,0,-ch*factor],[0,0,-ch*factor/3],
            [0,0,ch*factor/3],[0,0,ch*factor]], [[cw*factor*.22,cw*factor*.2],
            [cw*factor*1.55,cw*factor*1.4],[cw*factor*1.45,cw*factor*1.3],
            [cw*factor*.18,cw*factor*.16]],13+i,sides=9,segments=6))
    for i, center in enumerate(crown_sites):
        instance(crowns[0], 'crown_main_'+str(i),center,rng.uniform(0,math.tau))
    for i in range(3):
        center = [(crown_sites[0][j]+crown_sites[i+1][j])*.5 for j in range(3)]
        instance(crowns[1+i%2], 'crown_fill_'+str(i),center,rng.uniform(0,math.tau))
    colors = {10:[.24,.115,.047,1],11:[.31,.16,.065,1],13:[.29,.43,.105,1],14:[.40,.52,.14,1],15:[.48,.57,.18,1]}
    return dict(steps=steps,parts=parts,instances=instances,controls=asdict(c),controls_schema=controls_schema(),
        materials={str(k):dict(base_color=v,metallic=0,roughness=.92,double_sided=False) for k,v in colors.items()},
        checks=dict(root_anchor=list(base), ground_anchor=list(base), height=h,
            support_footprint=[p[:2] for p in support], support_points=support,
            root_footprint_radius=.8, junctions=junctions, trunk_points=trunk_points,
            crown_sites=crown_sites, source_slot=source_slot, expected_part_count=len(parts),
            expected_step_count=len(steps), expected_instance_count=len(instances)),
        notes=['Eight reusable capped native sweep parts; source-local construction before staging.',
               'Overlapping assembly junctions are separate meshes, not fused watertight botanical junctions.'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--schema', action='store_true')
    parser.add_argument('--controls', default='{}')
    parser.add_argument('--namespace', default='tree')
    parser.add_argument('--source-slot', type=int, default=40)
    parser.add_argument('--base', default='[0,0,0]', help='JSON root placement')
    args = parser.parse_args()
    print(json.dumps(controls_schema() if args.schema else recipe(json.loads(args.controls),
        namespace=args.namespace,source_slot=args.source_slot,base=json.loads(args.base)),indent=2))
