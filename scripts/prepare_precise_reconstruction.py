#!/usr/bin/env python3
"""Author source-quad quadrature, independent of the frozen acceptance grid.

This diagnostic author emits resolved IDs only for a fixed retained snapshot.
Interactive publication must replace them with exactly-one semantic face targets.
"""
import argparse
import math
from pathlib import Path
from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read
from dimensional_junction_oracles import oblique_y_target, variant_parameters
from diagnose_precise_y_finishing import validate_child_connectivity
from verify_precise_dimensional_panel import digest


def unit(v):
    length = math.sqrt(sum(x*x for x in v))
    assert length > 0
    return [x/length for x in v]


def frame(points):
    a, b, c = points
    u = [b[i]-a[i] for i in range(3)]
    v = [c[i]-a[i] for i in range(3)]
    return unit([u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]), unit(u)


def author_y(native, cc1, target=None, domain_name="junction.patch"):
    initial = native['payload']['initial']
    source = initial['mesh']
    outputs = initial['outputs']
    faces = {str(e['id']) for e in outputs['junction.patch']['entities']}
    assert 4 <= len(faces) <= 256
    vertices = {str(v) for f in faces for v in source['faces'][f]['vertices']}
    exterior = {str(v) for f, q in source['faces'].items() if f not in faces for v in q['vertices']}
    mouths = {str(e['id']) for i in range(3) for e in outputs[f'junction.vertices.incoming_section_{i}']['entities']}
    pins = vertices & (exterior | mouths)
    assert len(vertices) <= 324
    target = target or oblique_y_target(variant_parameters('baseline'))
    lift = lambda p: [p[0], p[1], target(p[0], p[1])]
    parents = validate_child_connectivity(source, cc1)
    child0 = {p['source_face']: q for q, p in parents.items() if p['source_corner'] == 0}
    # Sort using authored source coordinates, never acceptance errors or generated IDs.
    ordered = sorted(faces, key=lambda f: tuple(x for v in source['faces'][f]['vertices'] for x in source['vertices'][str(v)]))
    positions, frames = [], []
    for index, f in enumerate(ordered):
        child = cc1['faces'][child0[f]]
        q = [cc1['vertices'][str(v)] for v in child['vertices']]
        sample = dict(face=int(f), corner=0, triangle=0, barycentric=[0., 0., 1.])
        positions.append(dict(sample=sample, target=lift(q[2])))
        if index % math.ceil(len(ordered)/64) == 0:
            n, t = frame([lift(p) for p in q[:3]])
            frames.append(dict(sample=sample, normal=n, tangent=t, center=lift(q[2])))
    params = dict(constraints=dict(positions=positions, frames=frames, views=[], max_angle_radians=.1,
        solver=dict(regularization=.001, iterations=256, tolerance=.0001, max_displacement=1., max_error=.01)), bending_weight=.001)
    operation = dict(kind='subdivision_surface_fit', faces=sorted(map(int, faces)), pins=sorted(map(int, pins)), params=params)
    report = dict(scope='model-only fixed-snapshot authoring; not publication', domain=domain_name, faces=len(faces),
        vertices=len(vertices), pins=len(pins), incoming_mouth_vertices=len(mouths), exterior_shared_vertices=len(vertices & exterior),
        source_sha256=digest(source), source_coordinates_unchanged=True, positions=len(positions), frames=len(frames),
        authoring=f'one face-point position per source quad; frame every {math.ceil(len(ordered)/64)} coordinate-ordered quads, from independent target secants',
        target='oblique_y_target(variant_parameters(baseline)); no acceptance grid consulted',
        fixed_domain='all shared exterior source controls and all named incoming mouth controls; other domain interior controls explicitly authorized',
        frozen_acceptance='all original 1156 samples, unchanged thresholds and one CC pass')
    return source, operation, report



def author_original(source, cc1):
    from verify_precise_dimensional_panel import frozen_inputs, source_sections
    from verify_precise_panel_quality import quality_inputs
    fixture, _, _ = frozen_inputs()
    witnesses = read(ROOT/'docs/examples/full-profile-junction-witnesses.json')['sections']
    sections = source_sections(fixture['source'], witnesses)
    faces = [int(f) for f,q in source['faces'].items() if all(
        -6. <= source['vertices'][str(v)][0] <= 0. and -3. <= source['vertices'][str(v)][1] <= 3.
        and -2. <= source['vertices'][str(v)][2] <= 2. for v in q['vertices'])]
    assert len(faces) == 163
    outputs = {'junction.patch': dict(entities=[dict(kind='face',id=f) for f in faces])}
    for i, section in enumerate(sections):
        outputs[f'junction.vertices.incoming_section_{i}'] = dict(entities=[dict(kind='vertex',id=int(v)) for v in section['vertices']])
    native = dict(payload=dict(initial=dict(mesh=source,outputs=outputs)))
    # The analytic recipe itself is used over source quadrature; no acceptance grid is sampled.
    target = quality_inputs()[0][7][1]
    result = author_y(native, cc1, target, 'contained XY[-6,0]x[-3,3], Z[-2,2]')
    operation, report = result[1:]
    operation['params']['constraints']['solver']['max_displacement'] = .1
    report.update(target='independent authored analytic shared-branch recipe; extended over explicit source domain',
        frozen_acceptance='all original2890 samples, unchanged thresholds and one CC pass')
    return result



def audit_reconstruction(source, result, operation):
    """Audit topology/attributes and every source coordinate outside free interior."""
    from collections import Counter
    from verify_precise_dimensional_panel import exact_payload, stored_f32_metadata
    faces = set(map(str, operation['faces']))
    uses = Counter(tuple(sorted((q[i], q[(i+1)%4]))) for f in faces
                   for q in [source['faces'][f]['vertices']] for i in range(4))
    boundary = {str(v) for edge,count in uses.items() if count == 1 for v in edge}
    selected = {str(v) for f in faces for v in source['faces'][f]['vertices']}
    outside = {str(v) for f,q in source['faces'].items() if f not in faces for v in q['vertices']}
    fixed = (set(source['vertices'])-selected) | boundary | outside | set(map(str,operation['pins']))
    for field in ('faces','edges','game_attributes','next_id'):
        assert exact_payload(stored_f32_metadata(source[field]),stored_f32_metadata(result[field])), field
    assert source['vertices'].keys() == result['vertices'].keys()
    for v in fixed:
        assert exact_payload(source['vertices'][v],result['vertices'][v]), ('fixed source control moved',v)
    return dict(topology_and_fields_exact=True, fixed_controls_bit_exact=len(fixed),
                explicitly_authorized_interior_controls=len(set(source['vertices'])-fixed))


def named_commands(source, operation):
    """Translate diagnostic IDs to count-checked f64 spatial snapshot selections."""
    import copy
    def target(kind, low, high, count=1):
        query = dict(kind=kind+'_bounds',min=low,max=high)
        if kind != 'vertex': query['mode'] = 'contained'
        return dict(source=dict(kind='query',query=query),entity_kind=kind,min_count=count,max_count=count)
    commands = []
    mapped = {}
    for index, f in enumerate(operation['faces']):
        q = source['faces'][str(f)]['vertices']
        points = [source['vertices'][str(v)] for v in q]
        low = [min(p[i] for p in points) for i in range(3)]
        high = [max(p[i] for p in points) for i in range(3)]
        matches = [key for key,face in source['faces'].items() if all(
            all(low[i] <= source['vertices'][str(v)][i] <= high[i] for i in range(3)) for v in face['vertices'])]
        face_target = target('face', low, high, len(matches))
        for other in matches:
            if other == str(f):
                continue
            opoints = [source['vertices'][str(v)] for v in source['faces'][other]['vertices']]
            olow = [min(p[i] for p in opoints) for i in range(3)]
            ohigh = [max(p[i] for p in opoints) for i in range(3)]
            removed = [key for key in matches if all(all(olow[i] <= source['vertices'][str(v)][i] <= ohigh[i] for i in range(3)) for v in source['faces'][key]['vertices'])]
            assert str(f) not in removed, ('spatial bounds cannot distinguish face', f,other)
            if not removed:
                continue
            matches = [key for key in matches if key not in removed]
            face_target = dict(source=dict(kind='difference',target=face_target,exclude=target('face',olow,ohigh,len(removed))),entity_kind='face',min_count=len(matches),max_count=len(matches))
        assert matches == [str(f)], ('face spatial target not unique',f,matches)
        name = f'reconstruction_sample_{index}'
        mapped[f] = name
        commands.append(dict(command='select_target',name=name,target=face_target))
    if len(operation['faces']) == 256 and len(source['faces']) == 288:
        domain = dict(source=dict(kind='output',step='junction',role='patch'),entity_kind='face',min_count=256,max_count=256)
    else:
        domain = target('face',[-6.,-3.,-2.],[0.,3.,2.],len(mapped))
    def bounded_union(targets, kind):
        if len(targets) == 1: return targets[0]
        if len(targets) > 32:
            targets = [bounded_union(targets[i:i+32],kind) for i in range(0,len(targets),32)]
        count = sum(t['min_count'] for t in targets)
        return dict(source=dict(kind='union',targets=targets),entity_kind=kind,min_count=count,max_count=count)
    pin_targets = [target('vertex',source['vertices'][str(v)],source['vertices'][str(v)]) for v in operation['pins']]
    pin_target = (dict(source=dict(kind='output',step='junction',role='vertices.boundary'),entity_kind='vertex',min_count=32,max_count=32) if len(operation['faces']) == 256 and len(source['faces']) == 288 else bounded_union(pin_targets,'vertex'))
    commands += [dict(command='select_target',name='reconstruction_domain',target=domain),
        dict(command='select_target',name='reconstruction_pins',target=pin_target)]
    params = copy.deepcopy(operation['params'])
    for c in params['constraints']['positions'] + params['constraints']['frames']:
        if isinstance(c['sample']['face'], int):
            c['sample']['face'] = mapped[c['sample']['face']]
    edit = dict(command='apply_to_target',target=dict(source=dict(kind='named',name='reconstruction_domain'),entity_kind='face',min_count=len(mapped),max_count=len(mapped)),
                output_prefix='reconstructed',operation=dict(kind=operation['kind'],pins='reconstruction_pins',params=params))
    return [commands[i:i+256] for i in range(0,len(commands),256)] + [[edit]]


def typed_operation(operation):
    return dict(kind=operation['kind'],parameters={k:v for k,v in operation.items() if k != 'kind'})


def resolved_operation(operation):
    if 'parameters' in operation:
        return dict(kind=operation['kind'],**operation['parameters'])
    return operation

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--native', type=Path, required=True)
    p.add_argument('--original', action='store_true')
    p.add_argument('--cc1', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    a = p.parse_args()
    assert a.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    out = fresh_output(a.out)
    source, operation, report = (author_original if a.original else author_y)(read(a.native), read(a.cc1))
    save(out/'source.mesh.json', source)
    save(out/'operations.json', dict(source_path=str((out/'source.mesh.json').resolve()), operation=typed_operation(operation)))
    save(out/'authoring.json', report)
    save(out/'named-stages.json', named_commands(source, operation))

if __name__ == '__main__': main()
