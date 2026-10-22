#!/usr/bin/env python3
"""Run actual GPU/reference hatch programs, transactions and export."""
import argparse
import hashlib
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

D = Path(__file__).resolve().parent
R = D.parents[1]
p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, default=R/'target/release/mesh-cli')
p.add_argument('--out', type=Path, required=True)
a = p.parse_args()
O = a.out.resolve()
assert not O.exists() or not any(O.iterdir()), 'use a fresh evidence directory'
O.mkdir(parents=True, exist_ok=True)


def save(name, value):
    (O/name).write_text(json.dumps(value, indent=2)+'\n')


save('inputs.json', {str(f.relative_to(R) if f.is_relative_to(R) else f): hashlib.sha256(f.read_bytes()).hexdigest()
    for f in [a.binary.resolve(), D/'hatch-program.json', D/'assembly.json',
              D/'resized-assembly.json', D/'export-options.json', Path(__file__).resolve()]})


class Client:
    def __init__(self, reference=False, label=None):
        self.label = label or ('reference' if reference else 'gpu')
        self.p = subprocess.Popen([str(a.binary), 'run']+(['--reference'] if reference else []),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.rev = 0
        self.records = []

    def call(self, request, ok=True):
        self.p.stdin.write(json.dumps(request)+'\n')
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        assert line, 'CLI exited'
        value = json.loads(line)
        self.records.append(dict(request=request, ok=value['ok'], error=value.get('error'),
                                 diagnostic=value.get('diagnostic')))
        save('requests-'+self.label+'.json', self.records)
        if value['ok'] != ok:
            save('failure-'+self.label+'.json', value)
            raise AssertionError(value)
        if not ok:
            return value
        result = value['result']
        self.rev = result.get('current_revision', result.get('revision', self.rev))
        return result

    def apply(self, name, commands, ok=True):
        return self.call(dict(command='apply', request_id=name, expected_revision=self.rev,
                              commands=commands), ok)

    def mesh(self):
        return self.call(dict(command='get_mesh'))['mesh']

    def close(self):
        self.p.stdin.close()
        assert self.p.wait(timeout=30) == 0


program = json.loads((D/'hatch-program.json').read_text())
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


def checkpoint(client, mesh, label, manifest):
    closed(mesh)
    assert client.call(dict(command='intersections'))['intersections'] == []
    assert len(mesh['game_attributes']['uv1']) == len(mesh['faces']) == len(mesh['game_attributes']['colors'])
    for x in [4.75,6.25]:
        assert client.call(dict(command='ray_cast', origin=[x,0,2], direction=[0,0,-1]))['hit'] is None
    assert client.call(dict(command='ray_cast', origin=[0,0,2], direction=[0,0,-1]))['hit'] is None
    assert client.call(dict(command='ray_cast', origin=[5.5,0,2], direction=[0,0,-1]))['hit'] is not None
    resolved = client.call(dict(command='assemble', assembly=manifest))['assembly']
    for part in resolved['parts'].values():
        closed(part['mesh'])
    save('assembly-'+client.label+'-'+label+'.json', resolved)
    return resolved


both(lambda client: client.apply('hatch', [dict(command='define_program', program=program)]))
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
save('hatch-expectations.json', dict(samples=[dict(time=0, instances={i['name']: i['frame'] for i in resolved['instances']})], meshes=expectations))
g.call(dict(command='export_assembly_glb', path=str(O/'hatch.glb'), assembly=assembly, options=options))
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
    if step['name'] == 'frame_finish':
        step['action']['operation']['width'] = 2
for client, current in [(g, after), (c, after_ref)]:
    revision = client.rev
    failure = client.apply('collapsed_chamfer', [dict(command='replace_program', program=bad)], False)
    assert failure.get('diagnostic', {}).get('step') == 'frame_finish', failure
    assert client.rev == revision and client.mesh() == current
    save('collapse-rejection-'+client.label+'.json', failure)
    client.apply('invalid_parameter', [dict(command='set_parameters', values=dict(frame_scale=50))], False)
    assert client.rev == revision and client.mesh() == current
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
baseline_program = json.loads(json.dumps(program))
baseline_program['steps'] = [step for step in baseline_program['steps']
    if step['action'].get('operation',{}).get('kind') not in ['connected_bevel','edited_opening_rim']]
base = Client(True, 'baseline')
base.apply('baseline', [dict(command='define_program', program=baseline_program)])
save('baseline-mesh.json', base.mesh())
save('baseline-assembly.json', base.call(dict(command='assemble', assembly=assembly))['assembly'])
base.apply('baseline_resize', [dict(command='set_parameters', values=changed)])
save('baseline-resized-mesh.json', base.mesh())
save('baseline-resized-assembly.json', base.call(dict(command='assemble', assembly=changed_assembly))['assembly'])
base.close()
save('capabilities.json', g.call(dict(command='capabilities')))
save('report.json', dict(vertices=len(before['vertices']), faces=len(before['faces']),
    parts=len(resolved['parts']), instances=len(resolved['instances']),
    triangles=sum(v['triangle_count'] for v in expectations.values()), maxima=maxima,
    tolerance=2e-6, remaining_fields_exact=True, closed_parts=True,
    no_authoring_intersections=True, access_and_vents_open=True,
    all_faces_uv1_colors=True, undo_redo_native_continue=True,
    native_continue_canonical_equal=canonical_continue_equal,
    native_continue_canonical_topology_channels_edges=True,
    geometric_failure_atomic_both_backends=True, optimization='paused'))
g.close()
c.close()
print('Armored hatch acceptance passed')
