"""Faceted orchard tree built from capped, tapered cubic sweep parts.

All coordinates are authored in metres, Z up. Junctions intentionally overlap as
assembly instances; these are separate closed meshes, not a fused botanical solid.
"""
import math


def recipe():
    steps, parts, instances = [], [], []
    identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    base = [4.8, 3.8, 0]

    def source(name, controls, scales, material, sides=8, segments=8):
        name = 'tree_' + name
        pivot = [16 * (40 + len(parts)), 0, 0]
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

    def instance(part, name, offset=(0, 0, 0), angle=0):
        c, s = math.cos(angle), math.sin(angle)
        instances.append(dict(name='tree_' + name, part=part,
            placement=dict(kind='frame', frame=dict(
                translation=[base[j] + offset[j] for j in range(3)],
                rotation=[[c, -s, 0], [s, c, 0], [0, 0, 1]]))))

    trunk = source('trunk', [[0, 0, .04], [-.20, .05, 1.1],
                    [.30, -.07, 2.15], [.12, .03, 3.55]], [.33, .28, .18, .065], 10)
    instance(trunk, 'trunk_main')
    limbs = [
        ('west', [[.03, 0, 1.5], [-.35, -.03, 2.15], [-1.28, .10, 2.25], [-1.65, .1, 3.2]], [.19, .14, .10, .025]),
        ('east', [[.10, 0, 2.0], [.48, -.1, 2.3], [1.2, -.1, 2.8], [1.4, -.03, 3.45]], [.16, .13, .08, .02]),
        ('rear', [[.08, .03, 2.0], [.1, .4, 2.6], [.55, .9, 3.0], [.4, 1.12, 3.6]], [.14, .11, .07, .02]),
        ('front', [[.0, -.02, 2.0], [-.2, -.4, 2.5], [-.6, -.8, 2.9], [-.8, -.9, 3.45]], [.14, .10, .065, .02]),
    ]
    for name, controls, scales in limbs:
        instance(source(name, controls, scales, 11), name + '_main')
    root = source('root', [[0, 0, .20], [.35, 0, .14], [.65, .04, .045], [.88, .05, .03]], [.17, .15, .08, .018], 10, segments=5)
    for i, angle in enumerate([.1, 1.8, 3.4, 4.8]):
        instance(root, 'root_' + str(i), angle=angle)

    # Three reusable crown parts retain flat facets and distinct warm leaf shades.
    crowns = []
    for i, (width, depth, height) in enumerate([(1.05, .92, .85), (.82, .82, .67), (.70, .68, .61)]):
        crowns.append(source('crown_' + str(i), [[0, 0, -height], [0, 0, -height / 3],
            [0, 0, height / 3], [0, 0, height]],
            [[width * .22, depth * .22], [width * 1.55, depth * 1.55],
             [width * 1.45, depth * 1.45], [width * .18, depth * .18]], 13 + i,
            sides=9, segments=6))
    clusters = [(0, (-.10, .08, 4.20), .1), (0, (-1.38, .13, 3.65), .5),
                (0, (1.18, .02, 3.90), .15), (1, (.37, 1.04, 4.07), .7),
                (1, (-.78, -.89, 3.84), .3), (2, (-1.90, .03, 3.38), .8),
                (2, (1.83, .10, 3.58), .4), (2, (.46, -.67, 4.33), .9),
                (2, (-.55, .37, 4.72), .2)]
    for i, (part, offset, angle) in enumerate(clusters):
        instance(crowns[part], 'leaf_cluster_' + str(i), offset, angle)
    colors = {10: [.24, .115, .047, 1], 11: [.31, .16, .065, 1],
              13: [.29, .43, .105, 1], 14: [.40, .52, .14, 1], 15: [.48, .57, .18, 1]}
    materials = {str(key): dict(base_color=color, metallic=0, roughness=.92,
                              double_sided=False) for key, color in colors.items()}
    return dict(steps=steps, parts=parts, instances=instances, materials=materials,
                notes=['Tree trunk, bent limbs and roots use capped tapered cubic sweeps.',
                       'Nine faceted crown clusters reuse three warm green meshes.',
                       'Overlapping branch and canopy assembly instances are deliberate; botanical junctions are not fused or watertight connected.'])
