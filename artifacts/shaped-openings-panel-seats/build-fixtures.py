#!/usr/bin/env python3
"""Equipment enclosure with shared-outline cover, recessed seat and gasket."""
import json
from pathlib import Path

D = Path(__file__).resolve().parent
I = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]


def save(name, value):
    (D / name).write_text(json.dumps(value, indent=2) + '\n')


def par(name, scale=1, offset=0):
    return dict(parameter=name, scale=scale, offset=offset)


def target(source, lo=1, hi=4096):
    return dict(source=source, entity_kind='face', min_count=lo, max_count=hi)


def out(step, role='faces'):
    return target(dict(kind='output', step=step, role=role))


def mat(value):
    return target(dict(kind='query', query=dict(kind='material', material=value)))


def edit(name, selection, operation):
    return dict(name=name, action=dict(kind='edit', target=selection, operation=operation))


def game(name, selection, operation):
    return edit(name, selection, dict(kind='game', edit=operation))


def attrs(name, selection, color):
    return [game(name+'_uv1', selection, dict(kind='project_uv', projection=dict(
        kind='planar', origin=[0, 0, 0], u=[1, .17, .21], v=[.11, 1, .31]), channel=1)),
        game(name+'_color', selection, dict(kind='set_colors', rgba=color))]


# An orthogonal concave outline: one shallow notch in the right side. Every edge
# participates in cover/seat offsets; no unrelated manually sized cover is used.
outline = [[-1.5, -1], [1.5, -1], [1.5, -.3125], [1.125, -.3125],
           [1.125, .3125], [1.5, .3125], [1.5, 1], [-1.5, 1]]
access = [[par('panel_scale',x,-1.15),par('panel_scale',y)] for x,y in outline]
holes = [dict(name='access', shape=dict(kind='polygon', points=access))]
for i, y in enumerate([-.9, 0, .9]):
    holes.append(dict(name='vent_'+str(i), shape=dict(kind='slot', center=[2, y],
                     length=1.25, width=.3, segments=4)))
steps = [dict(name='housing_profile', action=dict(kind='profile',
    outer=dict(kind='rectangle', center=[0, 0], size=[par('width'), 3.5]), holes=holes)),
    edit('housing_extrude', out('housing_profile'), dict(kind='extrude_profile', height=par('depth')))]
steps += attrs('housing', mat(0), [.28, .38, .48, 1])
for i in range(3):
    steps.append(edit('vent_'+str(i)+'_rim', out('housing_extrude', 'cap'),
        dict(kind='shaped_opening_rim', hole='vent_'+str(i), width=par('rim_width'),
             segments=3, profile='round', corners='miter')))
    steps.append(edit('vent_'+str(i)+'_accent', out('vent_'+str(i)+'_rim', 'rim_faces'),
                      dict(kind='set_material', material=1)))
steps.append(game('housing_part', target(dict(kind='query', query=dict(kind='face_bounds',
    min=[-4, -2, -.01], max=[4, 2, 1], mode='contained'))),
    dict(kind='flatten', origin=[0, 0, 0], normal=[0, 0, 1], strength=0)))

# Explicitly separated authoring parts: their assembly frames restore support
# contact. This allows whole-document intersection checks during every edit.
steps.append(dict(name='cover_outline', action=dict(kind='append_profile',
    outer=dict(kind='polygon', points=[[par('panel_scale',x,8),par('panel_scale',y)] for x,y in outline]), holes=[])))
steps.append(edit('outline_material', out('cover_outline'), dict(kind='set_material', material=2)))
steps += attrs('outline', mat(2), [.62, .32, .12, 1])
steps.append(edit('panel_parts', out('cover_outline'), dict(kind='panel_seat', params=dict(
    gap=par('gap'), recess_depth=.25, lip_width=.1875, wall_width=.125,
    seat_thickness=.125, cover_thickness=.125, part_spacing=2, material=2,
    gasket=dict(width=.09375, thickness=.03125, material=4)))))
steps.append(edit('cover_material', out('panel_parts', 'cover'), dict(kind='set_material', material=3)))

# A separate ring exercises the holes-aware offset itself before extrusion.
steps.append(dict(name='trim_outline', action=dict(kind='append_profile',
    outer=dict(kind='polygon', points=[[par('panel_scale',x,-8),par('panel_scale',y)] for x,y in outline]),
    holes=[dict(name='trim_center', shape=dict(kind='rectangle', center=[-8, 0], size=[1.75, 1.25]))])))
steps.append(edit('trim_offset', out('trim_outline'), dict(kind='profile_offset_miter', distance=par('trim_offset'))))
steps.append(edit('trim_solid', out('trim_offset'), dict(kind='extrude_profile', height=.03125)))
steps.append(edit('trim_material', target(dict(kind='query',query=dict(kind='face_bounds',
    min=[-10,-2,-.01],max=[-6,2,.04],mode='contained'))), dict(kind='set_material', material=5)))
steps += attrs('trim', mat(5), [.1, .15, .18, 1])

# An open-topped enclosure body mates to the separate front housing plate.
steps.append(dict(name='case_outline', action=dict(kind='append_profile',
    outer=dict(kind='rectangle', center=[0,-6], size=[par('width'),3.5]), holes=[])))
steps.append(edit('case_shell', out('case_outline'), dict(kind='hollow_extrude',
    height=1.5, wall=.125, floor=.125)))
steps.append(edit('case_material', out('case_shell'), dict(kind='set_material', material=7)))
steps += attrs('case', mat(7), [.16,.2,.25,1])

# Four bolt heads are modeled once in a distant authoring region and instanced.
steps.append(dict(name='fastener', action=dict(kind='game_surface',
    surface=dict(kind='segmented_box', size=[.125, .125, .0625], divisions=[1, 1, 1]),
    origin=[0, 5, 0], material=6)))
steps += attrs('fastener', mat(6), [.8, .85, .9, 1])
# Existing hollow extrusion requires an attribute-free document. Establish the
# independent blanks first, then author channels and run attributed operations.
# append_profile permits each new outline in this nonempty document.
blank_order = ['housing_profile','housing_extrude','cover_outline','outline_material',
               'trim_outline','trim_offset','trim_solid','trim_material',
               'case_outline','case_shell','case_material']
by_name = {step['name']:step for step in steps}
steps = [by_name[name] for name in blank_order]+[step for step in steps if step['name'] not in blank_order]
program = dict(version=1, parameters=dict(width=dict(value=6.5, min=6.2, max=7),
    depth=dict(value=.5, min=.45, max=.7), rim_width=dict(value=.045, min=.025, max=.06),
    panel_scale=dict(value=1,min=1,max=1.125),
    gap=dict(value=.03125, min=.02, max=.06), trim_offset=dict(value=.03125, min=.015, max=.06)), steps=steps)
save('enclosure-program.json', program)


def frame(translation):
    return dict(translation=translation, rotation=I)


parts = [('housing_mesh', 'housing_part.faces', [0, 0, 0]),
         ('seat_mesh', 'panel_parts.seat', [8, 0, 0]),
         ('cover_mesh', 'panel_parts.cover', [8, 0, 2]),
         ('gasket_mesh', 'panel_parts.gasket', [8, 0, 4]),
         ('trim_mesh', 'trim_color.faces', [-8, 0, 0]),
         ('case_mesh', 'case_color.faces', [0, -6, 1.5]),
         ('fastener_mesh', 'fastener_color.faces', [0, 5, 0])]


def assembly(depth):
    instances = [('housing', 'housing_mesh', [0, 0, 0]),
                 ('case', 'case_mesh', [0, 0, 0]),
                 ('seat', 'seat_mesh', [-1.15, 0, depth]),
                 ('cover', 'cover_mesh', [-1.15, 0, depth]),
                 ('gasket', 'gasket_mesh', [-1.15, 0, depth]),
                 ('trim', 'trim_mesh', [-1.15, 0, depth+.01])]
    for i, (x, y) in enumerate([(-1.3, -.8), (-1.3, .8), (.95, -.8), (.95, .8)]):
        instances.append(('fastener_'+str(i), 'fastener_mesh', [x-1.15, y, depth-.0625]))
    return dict(parts=[dict(name=n, selection=s, pivot=p, sockets={}) for n, s, p in parts],
        instances=[dict(name=n, part=p, placement=dict(kind='frame', frame=frame(t))) for n, p, t in instances])


save('assembly.json', assembly(.5))
save('resized-assembly.json', assembly(.625))
colors = [[.22,.29,.38,1], [.9,.42,.08,1], [.12,.17,.21,1], [.4,.5,.6,1],
          [.05,.07,.09,1], [.15,.19,.24,1], [.75,.8,.85,1], [.12,.16,.22,1]]
save('export-options.json', dict(pivot=[0,0,0], materials={str(i): dict(base_color=c,
    metallic=.1 if i==4 else .65, roughness=.8 if i==4 else .35,
    double_sided=False, alpha_mode='OPAQUE') for i,c in enumerate(colors)}))
save('geometry-contract.json', dict(outline=outline, access=access, part_spacing=2,
    gap=.03125, changed_gap=.046875, recess_depth=.25, seat_thickness=.125,
    cover_thickness=.125, lip_width=.1875, wall_width=.125, gasket_width=.09375,
    gasket_thickness=.03125, changed_parameters=dict(width=6.75, depth=.625,
    rim_width=.055, gap=.046875, trim_offset=.046875, panel_scale=1.125)))
