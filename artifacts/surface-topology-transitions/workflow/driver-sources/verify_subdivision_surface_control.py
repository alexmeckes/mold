#!/usr/bin/env python3
"""Continue the retained face cage with inverse finite-subdivision controls.

Outputs are fresh, executor choice is explicit, and independent ordinary
subdivision measurements supplement shared-planner CPU/GPU equality.
"""
import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import struct
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('shape_control', ROOT/'scripts/verify_quad_shape_control.py')
shape = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shape)
local, surface, head, driver, previous = shape.local, shape.surface, shape.head, shape.driver, shape.previous
FIXTURE = ROOT/'artifacts/quad-shape-control/gpu/after-fair-cage.native.json.gz'

# This workflow has large derived-mesh reads. Keep a crash-readable journal,
# then emit the ordinary complete protocol once at shutdown. The shared runner
# and engine remain unchanged; every request and response is still retained.
_protocol_save = driver.check.save
_base_client = driver.check.Client


def journal_save(path, value):
    if path.name != 'protocol.json':
        return _protocol_save(path, value)
    with path.with_suffix('.jsonl').open('a') as stream:
        stream.write(json.dumps(value[-1], separators=(',', ':'))+'\n')


class JournalClient(_base_client):
    def close(self):
        try:
            super().close()
        finally:
            _protocol_save(self.output/'protocol.json', self.records)
            (self.output/'protocol.jsonl').unlink(missing_ok=True)


driver.check.save = journal_save
driver.check.Client = JournalClient


def f32(x):
    return struct.unpack('f', struct.pack('f', x))[0]


class Session(local.Session):
    def __init__(self, binary, output, reference, source):
        super().__init__(binary, output, reference)
        self.source = source
        self.call(dict(command='load', expected_revision=self.rev, path=str(source)))
        self.initial_mesh = self.mesh()

    def checkpoint(self, label):
        replay = driver.Session(self.binary, self.out/(label+'-replay'), self.reference)
        try:
            replay.call(dict(command='load', expected_revision=replay.rev, path=str(self.source)))
            if self.commands:
                replay.apply('surface-controls', self.commands)
            assert replay.mesh() == self.mesh()
            path = self.out/(label+'.native.json')
            replay.call(dict(command='save', path=str(path)))
            replay.evidence['exact_cage_replay'] = True
            return path
        finally:
            replay.finish()


def ordinary_samples(s, mesh, samples):
    """Locate each child using original vertices and topology, never generated IDs."""
    revision = s.rev
    fine = s.surface(dict(kind='subdivision', levels=1))['result']['evaluation']['mesh']
    assert s.rev == revision
    neighbors = defaultdict(set)
    for edge in fine['edges'].values():
        a, b = edge['vertices']
        neighbors[a].add(b)
        neighbors[b].add(a)
    result = []
    for sample in samples:
        q = mesh['faces'][str(sample['face'])]['vertices']
        i = sample['corner']
        v, nxt, prv = q[i], q[(i+1)%4], q[(i+3)%4]
        outgoing = neighbors[v] & neighbors[nxt]
        incoming = neighbors[v] & neighbors[prv]
        assert len(outgoing) == len(incoming) == 1
        eo, ei = next(iter(outgoing)), next(iter(incoming))
        children = [f['vertices'] for f in fine['faces'].values() if {v, eo, ei} <= set(f['vertices'])]
        assert len(children) == 1
        center = next(iter(set(children[0])-{v, eo, ei}))
        child = [v, eo, center, ei]
        tri = [0, 1, 2] if sample['triangle'] == 0 else [0, 2, 3]
        weights = [f32(w) for w in sample['barycentric']]
        weights = [w/sum(weights) for w in weights]
        result.append([sum(w*fine['vertices'][str(child[t])][k] for w, t in zip(weights, tri)) for k in range(3)])
    return result, fine


def named_samples(s, label, samples):
    mapped = []
    for i, sample in enumerate(samples):
        name = f'{label}_sample_{i}'
        local.named(s, name, [sample['face']], 'face')
        mapped.append(dict(sample, face=name))
    return mapped


def sample_vertex(mesh, faces, v):
    owners = [f for f in faces if v in mesh['faces'][str(f)]['vertices']]
    assert owners
    face = min(owners)
    return dict(face=face, corner=mesh['faces'][str(face)]['vertices'].index(v), triangle=0, barycentric=[1, 0, 0])


def audit(before, after, faces, pins, params, points, targets, report):
    assert before['faces'] == after['faces']
    assert before['edges'] == after['edges']
    assert before['game_attributes'] == after['game_attributes']
    assert before['next_id'] == after['next_id']
    boundary = set(previous.boundary(before, faces))
    inside = {v for f in faces for v in before['faces'][str(f)]['vertices']}
    fixed = (set(map(int, before['vertices']))-inside) | boundary | set(pins)
    assert all(before['vertices'][str(v)] == after['vertices'][str(v)] for v in fixed)
    motion = max(math.dist(p, after['vertices'][v]) for v, p in before['vertices'].items())
    assert 1e-6 < motion <= f32(params['max_displacement'])
    errors = [math.dist(p, [f32(x) for x in target]) for p, target in zip(points, targets)]
    assert max(errors) <= f32(params['max_error'])
    rms = math.sqrt(sum(e*e for e in errors)/len(errors))
    assert abs(rms-report['target_rms_error']) < 2e-7
    assert abs(max(errors)-report['target_max_error']) < 2e-7
    assert report['converged'] and report['projected_residual'] <= f32(params['tolerance'])
    assert report['normalized_quantization_error'] <= f32(params['tolerance'])/2
    assert abs(report['max_quantization_error']/report['normalization_edge_length']
               - report['normalized_quantization_error']) < 1e-15
    return dict(samples=len(points), independent_rms_error=rms, independent_max_error=max(errors),
                max_motion=motion, fixed_vertices=len(fixed), boundary_vertices=len(boundary),
                pins=len(pins), report=report, **head.closed(after, len(before['faces'])))


def handles(s):
    before = s.mesh()
    faces = surface.ids(s, 'fair_region', 25)
    pins = surface.ids(s, 'fair_landmark', 1, 'vertex')
    boundary = set(previous.boundary(before, faces))
    free = {v for f in faces for v in before['faces'][str(f)]['vertices']}-boundary-set(pins)
    center = [-.4, .55, -.25]
    v = min(free, key=lambda v: math.dist(before['vertices'][str(v)], center))
    samples = [sample_vertex(before, faces, v)]
    # Include a genuine child triangle interior, rather than only updated vertices.
    samples.append(dict(samples[0], triangle=1, barycentric=[.25, .5, .25]))
    initial, _ = ordinary_samples(s, before, samples)
    targets = [[f32(p[k]+([-.001, .004, .002][k])) for k in range(3)] for p in initial]
    named = named_samples(s, 'cheek', samples)
    solver = dict(regularization=.02, iterations=256, tolerance=1e-4, max_displacement=.015, max_error=.001)
    params = dict(handles=[dict(sample=a, target=b) for a, b in zip(named, targets)], solver=solver)
    report = s.surface(dict(kind='inspect_subdivision_surface_handles', selection='fair_region', pins='fair_landmark', params=params))['result']['report']
    head.apply(s, 'cheek_handles', dict(kind='subdivision_surface_handles', pins='fair_landmark', params=params), 'fair_region')
    after = s.snapshot('cheek-handles')
    actual, _ = ordinary_samples(s, after, samples)
    s.evidence['cheek_handles'] = audit(before, after, faces, pins, solver, actual, targets, report)
    # An impossible bound must fail after a preceding private command too.
    revision = s.rev
    bad = copy.deepcopy(params)
    bad['solver']['max_displacement'] = 1e-5
    bad['solver']['max_error'] = 1e-7
    bad['handles'][0]['target'][1] += .1
    s.apply('reject-infeasible-handles', [dict(command='set_selection', name='must_not_publish', selection=dict(entities=[])),
        dict(command='apply_to_selection', name='fair_region', operation=dict(kind='subdivision_surface_handles', params=bad))], ok=False)
    assert s.rev == revision and s.mesh() == after
    s.call(dict(command='resolve', name='must_not_publish'), ok=False)
    s.evidence['cheek_handles']['atomic_rejection'] = True


def region(s, name, prefixes):
    faces = []
    for role, count in prefixes:
        faces.extend(surface.ids(s, role, count))
    faces = sorted(set(faces))
    local.named(s, name, faces, 'face')
    assert len(faces) == 36
    return faces


def contour(s):
    before = s.mesh()
    faces = region(s, 'eyelid_region', [('right_eye_bands.band',16), ('right_eye_socket.sides',16), ('right_eye_socket.cap',4)])
    rim = surface.ids(s, 'right_eye_bands.vertices.loop_2', 8, 'vertex')
    center = [sum(before['vertices'][str(v)][k] for v in rim)/len(rim) for k in range(3)]
    rim.sort(key=lambda v: math.atan2(before['vertices'][str(v)][2]-center[2], before['vertices'][str(v)][0]-center[0]))
    samples = [sample_vertex(before, faces, v) for v in rim]
    initial, _ = ordinary_samples(s, before, samples)
    targets = [[f32(p[0]), f32(p[1]+.001), f32(center[2]+(p[2]-center[2])*1.03)] for p in initial]
    lengths = [math.dist(a,b) for a,b in zip(targets,targets[1:]+targets[:1])]
    total = sum(lengths)
    ats = [sum(lengths[:i])/total for i in range(len(targets))]
    named = named_samples(s, 'eyelid', samples)
    solver = dict(regularization=.02, iterations=256, tolerance=1e-4, max_displacement=.008, max_error=.0007)
    params = dict(points=targets, closed=True, samples=[dict(sample=a, at=t) for a,t in zip(named,ats)], solver=solver)
    report = s.surface(dict(kind='inspect_subdivision_contour_fit', selection='eyelid_region', params=params))['result']['report']
    head.apply(s, 'eyelid_contour', dict(kind='subdivision_contour_fit', params=params), 'eyelid_region')
    after = s.snapshot('eyelid-contour')
    actual, _ = ordinary_samples(s, after, samples)
    s.evidence['eyelid_contour'] = audit(before, after, faces, [], solver, actual, targets, report['solver'])
    s.evidence['eyelid_contour']['closed_authored_curve'] = True


def patch(s):
    before = s.mesh()
    faces = region(s, 'lip_region_fit', [('lip_bands.band',16), ('mouth_cavity.sides',16), ('mouth_cavity.cap',4)])
    rim = surface.ids(s, 'lip_bands.vertices.loop_2', 8, 'vertex')
    samples = [sample_vertex(before, faces, v) for v in rim]
    initial, fine = ordinary_samples(s, before, samples)
    # A translated copy of the evaluated head is a valid explicit curved target.
    # Retain only its local lip faces as projection candidates.
    reference = copy.deepcopy(fine)
    for p in reference['vertices'].values():
        p[1] = f32(p[1]+.003)
    selected = [int(fid) for fid,f in reference['faces'].items()
                if any(v in rim for v in f['vertices'])]
    assert 8 <= len(selected) <= 128
    # The JSONL boundary is 1 MiB. Embed only the selected patch, retaining
    # precisely the original selected triangles and their revision-scoped IDs.
    reference['faces'] = {str(f):reference['faces'][str(f)] for f in selected}
    vertices = {v for f in reference['faces'].values() for v in f['vertices']}
    edges = {frozenset((a,b)) for f in reference['faces'].values()
             for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
    reference['vertices'] = {v:p for v,p in reference['vertices'].items() if int(v) in vertices}
    reference['edges'] = {e:value for e,value in reference['edges'].items() if frozenset(value['vertices']) in edges}
    for channel in reference['game_attributes']:
        reference['game_attributes'][channel] = {f:values for f,values in reference['game_attributes'][channel].items() if int(f) in selected}
    named = named_samples(s, 'lip', samples)
    solver = dict(regularization=.02, iterations=256, tolerance=1e-4, max_displacement=.009, max_error=.0007)
    params = dict(samples=named, reference=dict(mesh=reference, faces=selected, max_distance=.01), solver=solver)
    assert len(json.dumps(params).encode()) < 900_000
    report = s.surface(dict(kind='inspect_subdivision_patch_fit', selection='lip_region_fit', params=params))['result']['report']
    head.apply(s, 'lip_patch_fit', dict(kind='subdivision_patch_fit', params=params), 'lip_region_fit')
    after = s.snapshot('lip-reference-fit')
    actual, _ = ordinary_samples(s, after, samples)
    # Independently project to the selected reference triangles, using the
    # standard closest-point region test implemented below.
    triangles = [[reference['vertices'][str(v)] for v in tri] for f in selected for tri in surface.triangles(reference['faces'][str(f)])]
    targets = [min((closest(p,t) for t in triangles), key=lambda q: math.dist(p,q)) for p in initial]
    s.evidence['lip_patch_fit'] = audit(before, after, faces, [], solver, actual, targets, report['solver'])
    errors = [min(math.dist(p,closest(p,t)) for t in triangles) for p in actual]
    assert max(errors) <= f32(solver['max_error'])
    assert abs(max(errors)-report['reference_max_error']) < 2e-7
    s.evidence['lip_patch_fit'].update(selected_reference_faces=len(selected), independent_reference_max_error=max(errors), reference_report=report)


def closest(p, triangle):
    a,b,c = triangle
    sub = lambda a,b: [x-y for x,y in zip(a,b)]
    dot = lambda a,b: sum(x*y for x,y in zip(a,b))
    add = lambda a,b,t: [x+t*y for x,y in zip(a,b)]
    ab,ac,ap = sub(b,a),sub(c,a),sub(p,a)
    d1,d2 = dot(ab,ap),dot(ac,ap)
    if d1 <= 0 and d2 <= 0: return a
    bp = sub(p,b); d3,d4 = dot(ab,bp),dot(ac,bp)
    if d3 >= 0 and d4 <= d3: return b
    vc = d1*d4-d3*d2
    if vc <= 0 and d1 >= 0 and d3 <= 0: return add(a,ab,d1/(d1-d3))
    cp = sub(p,c); d5,d6 = dot(ab,cp),dot(ac,cp)
    if d6 >= 0 and d5 <= d6: return c
    vb = d5*d2-d1*d6
    if vb <= 0 and d2 >= 0 and d6 <= 0: return add(a,ac,d2/(d2-d6))
    va = d3*d6-d5*d4
    if va <= 0 and d4-d3 >= 0 and d5-d6 >= 0: return add(b,sub(c,b),(d4-d3)/((d4-d3)+(d5-d6)))
    return [a[k]+(vb*ab[k]+vc*ac[k])/(va+vb+vc) for k in range(3)]


def run(binary, output, reference, source):
    s = Session(binary, output, reference, source)
    try:
        for operation in ('subdivision_surface_handles','subdivision_contour_fit','subdivision_patch_fit'):
            s.call(dict(command='describe_operation',operation=operation))
        before = s.snapshot('before-controls-cage')
        poles = [surface.ids(s, f'corner_route.vertices.pole_{valence}',1,'vertex')[0] for valence in (3,5)]
        row = surface.ids(s,'row_profile.vertices.row',6,'vertex')
        controls = shape.pose_controls(s,before,poles)
        before_path = s.checkpoint('before-controls-cage')
        handles(s)
        contour(s)
        patch(s)
        after = s.snapshot('after-controls-cage')
        after_path = s.checkpoint('after-controls-cage')
        selected = surface.ids(s,'fair_region',25)
        scale = shape.bending(before,selected)[1]
        for stage,path,cage in [('before',before_path,before),('after',after_path,after)]:
            shape.pose_set(s,path,stage,cage,controls,row,poles,selected,scale)
        s.evidence['native_pose_continuation'] = 'both checkpoints reload exactly; same frozen blink and smile controls'
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    args=parser.parse_args(); output=args.out.resolve(); binary=args.binary.resolve()
    output.mkdir(parents=True,exist_ok=False)
    source=output/'source.native.json'
    source.write_bytes(gzip.decompress(FIXTURE.read_bytes()))
    digest=hashlib.sha256(binary.read_bytes()).hexdigest()
    modes=('reference','gpu') if args.mode=='both' else (args.mode,)
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        tasks=[pool.submit(run,binary,output/mode,mode=='reference',source) for mode in modes]
        for task in tasks: task.result()
    comparison={}
    if args.mode=='both':
        for pattern,key in [('*-mesh.json','exact_mesh_pairs'),('*.glb','byte_identical_glb_pairs')]:
            files=list((output/'reference').glob(pattern))
            assert {p.name for p in files} == {p.name for p in (output/'gpu').glob(pattern)}
            for p in files: assert p.read_bytes() == (output/'gpu'/p.name).read_bytes(),p.name
            comparison[key]=len(files)
    assert hashlib.sha256(binary.read_bytes()).hexdigest()==digest
    driver.save(output/'summary.json',dict(status='pass',binary_sha256=digest,comparison=comparison,
        fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        helper_sha256={str(Path(m.__file__).relative_to(ROOT)):hashlib.sha256(Path(m.__file__).read_bytes()).hexdigest()
                       for m in (shape,shape.detail,local,surface,previous,head,driver)}))


if __name__=='__main__':
    main()
