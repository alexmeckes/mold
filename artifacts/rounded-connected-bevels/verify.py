#!/usr/bin/env python3
"""Run actual GPU/reference equipment housing programs, transactions and export."""
import argparse
import hashlib
import json
import importlib.util
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

D = Path(__file__).resolve().parent
R = D.parents[1]
p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, default=R/'target/release/mesh-cli')
p.add_argument('--out', type=Path, required=True)
a = p.parse_args()
O = a.out.resolve()
O.mkdir(parents=True, exist_ok=False)
spec=importlib.util.spec_from_file_location('geometry_check',R/'scripts/check.py')
check=importlib.util.module_from_spec(spec);spec.loader.exec_module(check)
clients=[]


def save(name, value):
    (O/name).write_text(json.dumps(value, indent=2)+'\n')


save('inputs.json', {str(f.relative_to(R) if f.is_relative_to(R) else f): hashlib.sha256(f.read_bytes()).hexdigest()
    for f in [a.binary.resolve(), D/'housing-program.json', D/'assembly.json',
              D/'resized-assembly.json', D/'rounded-probe-program.json', D/'export-options.json',D/'geometry-contract.json',D/'build-fixtures.py',D/'audit-geometry.py',D/'audit-export.py',R/'scripts/check.py', Path(__file__).resolve()]})


class Client(check.Client):
    def __init__(self, reference=False, label=None):
        self.label = label or ('reference' if reference else 'gpu')
        output=O/'sessions'/self.label
        output.mkdir(parents=True,exist_ok=False)
        super().__init__(a.binary,output,reference,response_timeout=120,shutdown_timeout=10)
        self.rev=0
        self.closed=False
        clients.append(self)

    def call(self, request, ok=True):
        result=super().call(request,ok)
        if ok:self.rev=result.get('current_revision',result.get('revision',self.rev))
        return result

    def apply(self,name,commands,ok=True):
        return self.call(dict(command='apply',request_id=name,expected_revision=self.rev,commands=commands),ok)

    def mesh(self):
        return self.call(dict(command='get_mesh'))['mesh']

    def close(self):
        if not self.closed:
            self.closed=True
            super().close()


def main():
    program = json.loads((D/'housing-program.json').read_text())
    assembly = json.loads((D/'assembly.json').read_text())
    changed_assembly = json.loads((D/'resized-assembly.json').read_text())
    options = json.loads((D/'export-options.json').read_text())
    contract = json.loads((D/'geometry-contract.json').read_text())
    g, c = Client(), Client(True)


    def both(function):
        with ThreadPoolExecutor(max_workers=2) as pool:
            futures = [pool.submit(function, client) for client in [g, c]]
            for future in futures:
                future.result()


    maxima = dict(position=0., uv0=0., uv1=0.)


    def delta(x, y):
        if isinstance(x, list):
            assert len(x) == len(y)
            return max((delta(v, w) for v, w in zip(x, y)), default=0.)
        return abs(x-y)


    def compare(x, y):
        assert x.keys() == y.keys() and x['vertices'].keys() == y['vertices'].keys()
        maxima['position'] = max(maxima['position'], max(delta(x['vertices'][k], y['vertices'][k]) for k in x['vertices']))
        assert x['faces'].keys() == y['faces'].keys()
        for key in x['faces']:
            f, h = dict(x['faces'][key]), dict(y['faces'][key])
            maxima['uv0'] = max(maxima['uv0'], delta(f.pop('corner_uvs'), h.pop('corner_uvs')))
            assert f == h, key
        f, h = dict(x.get('game_attributes', {})), dict(y.get('game_attributes', {}))
        fu, hu = f.pop('uv1', {}), h.pop('uv1', {})
        assert fu.keys() == hu.keys()
        for key in fu:
            maxima['uv1'] = max(maxima['uv1'], delta(fu[key], hu[key]))
        assert f == h
        for key in x.keys()-{'vertices', 'faces', 'game_attributes'}:
            assert x[key] == y[key], key
        assert max(maxima.values()) <= 2e-6, maxima


    def canonical_mesh(mesh):
        """Ignore allocator/entity IDs, retaining every represented topology/channel value.

        This fixture has distinct represented positions. Require that property rather
        than collapsing coincident vertices and accidentally hiding a connectivity edit.
        Corner order (including hole starts/names and declared quad diagonals) remains
        exact; face/edge map iteration order and fresh entity IDs are immaterial.
        """
        positions = {key: tuple(value) for key, value in mesh['vertices'].items()}
        assert len(set(positions.values())) == len(positions), 'ambiguous coincident fixture vertices'
        ordered = sorted(positions.values())
        indices = {position: i for i, position in enumerate(ordered)}
        vertices = {key: indices[position] for key, position in positions.items()}
        channels = mesh.get('game_attributes', {})
        assert channels.keys() <= {'uv1', 'colors'}, 'unhandled canonical face channel'
        for values in channels.values():
            assert values.keys() <= mesh['faces'].keys(), 'channel refers to absent face'
        faces = []
        for key, face in mesh['faces'].items():
            value = dict(face)
            value['vertices'] = [vertices[str(v)] for v in face['vertices']]
            value['game_attributes'] = {channel: values[key] for channel, values in channels.items()
                if key in values}
            for values in value['game_attributes'].values():
                assert len(values) == len(face['vertices']), 'invalid per-corner channel length'
            faces.append(value)
        edges = []
        for edge in mesh['edges'].values():
            value = dict(edge)
            value['vertices'] = sorted(vertices[str(v)] for v in edge['vertices'])
            edges.append(value)
        stable = lambda value: json.dumps(value, sort_keys=True, separators=(',', ':'))
        return dict(vertices=ordered, faces=sorted(faces, key=stable), edges=sorted(edges, key=stable),
            channel_presence=sorted(channels),
            extra_fields={key: value for key, value in mesh.items()
                if key not in {'vertices', 'faces', 'edges', 'game_attributes', 'next_id'}})


    def closed(mesh):
        edges = {}
        for face in mesh['faces'].values():
            starts = [0]+face.get('hole_starts', [])+[len(face['vertices'])]
            for lo, hi in zip(starts, starts[1:]):
                ring = face['vertices'][lo:hi]
                for x, y in zip(ring, ring[1:]+ring[:1]):
                    key = tuple(sorted([x, y]))
                    edges.setdefault(key, []).append((x, y))
        assert edges and all(len(v)==2 and v[0]==v[1][::-1] for v in edges.values())


    def component_faces(mesh,seed):
        edges={}
        for fid,face in mesh['faces'].items():
            starts=[0]+face.get('hole_starts',[])+[len(face['vertices'])]
            for lo,hi in zip(starts,starts[1:]):
                ring=face['vertices'][lo:hi]
                for a,b in zip(ring,ring[1:]+ring[:1]):edges.setdefault(tuple(sorted([a,b])),[]).append(fid)
        adjacent={fid:set() for fid in mesh['faces']}
        for owners in edges.values():
            for fid in owners:adjacent[fid].update(owners)
        found={seed};pending=[seed]
        while pending:
            for neighbor in adjacent[pending.pop()]:
                if neighbor not in found:found.add(neighbor);pending.append(neighbor)
        return found

    def checkpoint(client, mesh, label, manifest):
        closed(mesh)
        assert client.call(dict(command='intersections'))['intersections'] == []
        assert len(mesh['game_attributes']['uv1']) == len(mesh['faces']) == len(mesh['game_attributes']['colors'])
        scale=1.1 if label=='resized' else 1
        for x,y in [(4.75,.5),(6.25,.5),(5.5,-.5),(-2.8*scale,0)]:
            assert client.call(dict(command='ray_cast', origin=[x,y,2], direction=[0,0,-1]))['hit'] is None
        assert client.call(dict(command='ray_cast', origin=[5.5,0,2], direction=[0,0,-1]))['hit'] is not None
        floor=client.call(dict(command='ray_cast',origin=[0,0,2],direction=[0,0,-1]))['hit']
        expected_floor=(1 if label=='resized' else .8)-.55
        assert floor is not None and abs(floor['point'][2]-expected_floor)<3e-6
        resolved = client.call(dict(command='assemble', assembly=manifest))['assembly']
        for part in resolved['parts'].values():
            closed(part['mesh'])
        housing=resolved['parts']['housing_mesh']['mesh']
        assert set(housing['faces'])=={fid for fid,f in mesh['faces'].items() if f['material']==0}
        assert component_faces(mesh,next(iter(housing['faces'])))==set(housing['faces'])
        assert sum(len(p['mesh']['faces']) for p in resolved['parts'].values())==len(mesh['faces'])
        save('assembly-'+client.label+'-'+label+'.json', resolved)
        return resolved


    both(lambda client: client.apply('housing', [dict(command='define_program', program=program)]))
    before, reference = g.mesh(), c.mesh()
    compare(before, reference)
    save('mesh.json', before)
    save('reference-mesh.json', reference)
    resolved = checkpoint(g, before, 'default', assembly)
    checkpoint(c, reference, 'default', assembly)
    save('assembly-output.json', resolved)
    expectations = {}
    for instance in resolved['instances']:
        mesh = resolved['parts'][instance['part']]['mesh']
        frame = instance['frame']
        points = [[frame['translation'][k]+sum(frame['rotation'][k][j]*v[j] for j in range(3))
            for k in range(3)] for v in mesh['vertices'].values()]
        expectations[instance['name']] = dict(
            triangle_count=sum(len(f['vertices'])+2*len(f.get('hole_starts', []))-2 for f in mesh['faces'].values()),
            world_bounds={s: [fn(v[k] for v in points) for k in range(3)] for s, fn in [('min', min), ('max', max)]},
            uv0=True, uv1=True, colors=True,
            material_names=[f'material_{m}' for m in sorted({f['material'] for f in mesh['faces'].values()})])
    save('housing-expectations.json', dict(samples=[dict(time=0, instances={i['name']: i['frame'] for i in resolved['instances']})], meshes=expectations))
    g.call(dict(command='export_assembly_glb', path=str(O/'housing.glb'), assembly=assembly, options=options))
    g.call(dict(command='save', path=str(O/'document.json')))
    changed = contract['changed_parameters']
    both(lambda client: client.apply('resize', [dict(command='set_parameters', values=changed)]))
    after, after_ref = g.mesh(), c.mesh()
    compare(after, after_ref)
    save('resized-mesh.json', after)
    save('resized-reference-mesh.json', after_ref)
    checkpoint(g, after, 'resized', changed_assembly)
    checkpoint(c, after_ref, 'resized', changed_assembly)

    # Exercise an actual geometric failure, in addition to parameter-bound checking.
    bad = json.loads(json.dumps(program))
    for name, value in changed.items():
        bad['parameters'][name]['value'] = value
    for step in bad['steps']:
        if step['name'] == 'housing_finish':
            step['action']['operation']['width'] = 2
    for client, current in [(g, after), (c, after_ref)]:
        revision = client.rev
        snapshot=client.call(dict(command='inspect'));history=client.call(dict(command='history'))
        failure = client.apply('collapsed_round', [dict(command='replace_program', program=bad)], False)
        assert failure.get('diagnostic', {}).get('step') == 'housing_finish', failure
        assert failure['revision']==revision
        assert client.mesh()==current and client.rev==revision
        assert client.call(dict(command='inspect'))==snapshot and client.call(dict(command='history'))==history
        save('collapse-rejection-'+client.label+'.json', failure)
        client.apply('invalid_parameter', [dict(command='set_parameters', values=dict(housing_scale=50))], False)
        assert client.mesh()==current and client.rev==revision
        assert client.call(dict(command='inspect'))==snapshot and client.call(dict(command='history'))==history
    g.call(dict(command='undo', expected_revision=g.rev))
    assert g.mesh() == before
    g.call(dict(command='redo', expected_revision=g.rev))
    assert g.mesh() == after
    g.call(dict(command='save', path=str(O/'resized-document.json')))
    r = Client(label='continued')
    r.call(dict(command='load', path=str(O/'resized-document.json'), expected_revision=0))
    assert r.mesh() == after
    r.apply('continue', [dict(command='set_parameters', values={k:v['value'] for k,v in program['parameters'].items()})])
    again = r.mesh()
    canonical_continue_equal = canonical_mesh(again) == canonical_mesh(before)
    assert canonical_continue_equal, 'native continuation changed canonical mesh topology or attributes'
    checkpoint(r, again, 'continued', assembly)
    r.close()
    probe_program=json.loads((D/'rounded-probe-program.json').read_text())
    probes=[Client(False,'rounded-gpu'),Client(True,'rounded-reference')]
    for probe in probes:
        result=probe.apply('rounded_probe',[dict(command='define_program',program=probe_program)])
        save('rounded-provenance-'+probe.label.removeprefix('rounded-')+'-default.json',next(v for v in result['receipt']['provenance'] if v.get('program_step')=='housing_finish'))
    probe_meshes=[probe.mesh() for probe in probes]
    compare(*probe_meshes)
    for probe,mesh in zip(probes,probe_meshes):
        save('rounded-'+probe.label.removeprefix('rounded-')+'-default-mesh.json',mesh)
        save('rounded-assembly-'+probe.label.removeprefix('rounded-')+'-default.json',probe.call(dict(command='assemble',assembly=assembly))['assembly'])
    for probe in probes:
        result=probe.apply('rounded_resize',[dict(command='set_parameters',values=changed)])
        save('rounded-provenance-'+probe.label.removeprefix('rounded-')+'-resized.json',next(v for v in result['receipt']['provenance'] if v.get('program_step')=='housing_finish'))
    probe_meshes=[probe.mesh() for probe in probes]
    compare(*probe_meshes)
    for probe,mesh in zip(probes,probe_meshes):
        save('rounded-'+probe.label.removeprefix('rounded-')+'-resized-mesh.json',mesh)
        save('rounded-assembly-'+probe.label.removeprefix('rounded-')+'-resized.json',probe.call(dict(command='assemble',assembly=changed_assembly))['assembly'])
        probe.close()
    baseline_program = json.loads(json.dumps(probe_program))
    baseline_program['steps'] = [step for step in baseline_program['steps']
        if step['action'].get('operation',{}).get('kind') not in ['rounded_bevel','edited_opening_rim']
        and not step['name'].endswith('_front_material') and step['name'] != 'housing_round_shading']
    base = Client(True, 'baseline')
    base.apply('baseline', [dict(command='define_program', program=baseline_program)])
    save('baseline-mesh.json', base.mesh())
    save('baseline-assembly.json', base.call(dict(command='assemble', assembly=assembly))['assembly'])
    base.apply('baseline_resize', [dict(command='set_parameters', values=changed)])
    save('baseline-resized-mesh.json', base.mesh())
    save('baseline-resized-assembly.json', base.call(dict(command='assemble', assembly=changed_assembly))['assembly'])
    base.close()
    save('capabilities.json', g.call(dict(command='capabilities')))
    report=dict(vertices=len(before['vertices']), faces=len(before['faces']),
        parts=len(resolved['parts']), instances=len(resolved['instances']),
        triangles=sum(v['triangle_count'] for v in expectations.values()), maxima=maxima,
        tolerance=2e-6, remaining_fields_exact=True, closed_parts=True,
        no_authoring_intersections=True, access_and_vents_open=True,
        all_faces_uv1_colors=True, undo_redo_native_continue=True,
        native_continue_canonical_equal=canonical_continue_equal,
        native_continue_canonical_topology_channels_edges=True,
        geometric_failure_atomic_both_backends=True,complete_document_failure_atomic_both_backends=True,complete_housing_component=True,authoring_components=3,optimization='paused')
    g.close()
    c.close()
    return report

report=dict(status='running')
try:
    report=main()
except BaseException as error:
    report=dict(status='fail',error=str(error) or type(error).__name__,traceback=traceback.format_exc())
    raise
finally:
    shutdown_errors=[]
    for client in clients:
        try:client.close()
        except BaseException as error:shutdown_errors.append(str(error))
    if shutdown_errors:report.update(status='fail',shutdown_errors=shutdown_errors)
    elif report.get('status')!='fail':report['status']='pass'
    save('report.json',report)
    if shutdown_errors:raise RuntimeError(shutdown_errors)
print('Rounded equipment housing acceptance passed')
