#!/usr/bin/env python3
"""Directional, frame and orthographic-contour controls on the retained head cage."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('surface_control', ROOT/'scripts/verify_subdivision_surface_control.py')
control = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(control)
shape, local, surface, head, driver, previous = control.shape, control.local, control.surface, control.head, control.driver, control.previous
FIXTURE = ROOT/'artifacts/subdivision-surface-control/gpu/after-controls-cage.native.json.gz'
f32 = control.f32



class Session(control.Session):
    def checkpoint(self, label):
        replay = driver.Session(self.binary, self.out/(label+'-replay'), self.reference)
        try:
            replay.call(dict(command='load', expected_revision=replay.rev, path=str(self.source)))
            if self.commands:
                # The inherited checkpoint retains earlier surface-control receipts.
                # This workflow owns its replay IDs; a reused ID must still conflict.
                replay.apply('subdivision-form-controls-'+label, self.commands)
            assert replay.mesh() == self.mesh()
            path = self.out/(label+'.native.json')
            replay.call(dict(command='save', path=str(path)))
            replay.evidence['exact_cage_replay'] = True
            return path
        finally:
            replay.finish()


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def unit(a):
    length = math.sqrt(dot(a, a))
    assert length > 0 and math.isfinite(length)
    return [x/length for x in a]


def angle(a, b):
    return math.atan2(math.sqrt(dot(cross(a, b), cross(a, b))), dot(a, b))


def rotate(v, axis, radians):
    axis = unit(axis)
    c, s = math.cos(radians), math.sin(radians)
    crossed = cross(axis, v)
    return [v[k]*c+crossed[k]*s+axis[k]*dot(axis, v)*(1-c) for k in range(3)]


def frames(s, mesh, samples):
    # Obtain the three actual ordinary-subdivision vertices independently of the
    # new frame evaluator, using source-topology correspondence in the old driver.
    corners = []
    for sample in samples:
        for i in range(3):
            bary = [0., 0., 0.]
            bary[i] = 1.
            corners.append(dict(sample, barycentric=bary))
    vertices, _ = control.ordinary_samples(s, mesh, corners)
    out = []
    for i, sample in enumerate(samples):
        tri = vertices[i*3:i*3+3]
        weights = [f32(v) for v in sample['barycentric']]
        total = sum(weights)
        weights = [v/total for v in weights]
        out.append(dict(point=[sum(w*p[k] for w, p in zip(weights, tri)) for k in range(3)],
                        triangle=tri, tangent=unit(sub(tri[1], tri[0])),
                        normal=unit(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])))))
    return out


def invariant_audit(before, after, selected, pins, solver, report):
    for key in ('faces', 'edges', 'game_attributes', 'next_id'):
        assert before[key] == after[key], key
    boundary = set(previous.boundary(before, selected))
    vertices = {v for f in selected for v in before['faces'][str(f)]['vertices']}
    fixed = (set(map(int, before['vertices']))-vertices) | boundary | set(pins)
    assert all(before['vertices'][str(v)] == after['vertices'][str(v)] for v in fixed)
    motion = max(math.dist(p, after['vertices'][v]) for v, p in before['vertices'].items())
    assert 1e-6 < motion <= f32(solver['max_displacement'])
    assert report['converged'] and report['projected_residual'] <= f32(solver['tolerance'])
    assert report['normalized_quantization_error'] <= f32(solver['tolerance'])/2
    assert report['objective'] <= report['initial_objective']
    return dict(max_cage_motion=motion, fixed_vertices=len(fixed), boundary_vertices=len(boundary),
                pins=len(pins), solver=report, **head.closed(after, len(before['faces'])))


def cheek_samples(s, mesh):
    selected = surface.ids(s, 'fair_region', 25)
    pins = surface.ids(s, 'fair_landmark', 1, 'vertex')
    boundary = set(previous.boundary(mesh, selected))
    free = {v for f in selected for v in mesh['faces'][str(f)]['vertices']}-boundary-set(pins)
    v = min(free, key=lambda v: math.dist(mesh['vertices'][str(v)], [-.4,.55,-.25]))
    sample = control.sample_vertex(mesh, selected, v)
    return selected, pins, [sample, dict(sample, triangle=1, barycentric=[.25,.5,.25])]


def directional(s):
    before = s.mesh()
    selected, pins, samples = cheek_samples(s, before)
    samples = samples[:1]
    source = frames(s, before, samples)
    named = control.named_samples(s, 'form_cheek', samples)
    queried = s.surface(dict(kind='sample_subdivision_frames', samples=named))['result']['frames']
    assert math.dist(queried[0]['point'], source[0]['point']) < 1e-12
    assert angle(queried[0]['normal'], source[0]['normal']) < 1e-10
    distance = .003
    solver = dict(regularization=.01, iterations=256, tolerance=1e-4, max_displacement=.015, max_error=.0004)
    params = dict(handles=[dict(sample=named[0], motion=dict(kind='normal', distance=distance))], solver=solver)
    report = s.surface(dict(kind='inspect_subdivision_directional_handles', selection='fair_region', pins='fair_landmark', params=params))['result']['report']
    head.apply(s, 'cheek_normal', dict(kind='subdivision_directional_handles', pins='fair_landmark', params=params), 'fair_region')
    after = s.snapshot('cheek-normal')
    actual = frames(s, after, samples)[0]['point']
    initial = source[0]['point']
    normal = source[0]['normal']
    target = [p+f32(distance)*n for p,n in zip(initial,normal)]
    delta = sub(actual,initial)
    along = dot(delta,normal)
    forbidden = math.sqrt(sum((d-along*n)**2 for d,n in zip(delta,normal)))
    error = math.dist(actual,target)
    assert error <= f32(solver['max_error']) and forbidden <= f32(solver['max_error'])
    assert abs(error-report['authored_target_max_error']) < 2e-10
    assert abs(forbidden-report['forbidden_motion_max_error']) < 2e-10
    evidence = invariant_audit(before,after,selected,pins,solver,report['solver'])
    evidence.update(independent_target_error=error, independent_forbidden_motion=forbidden,
                    source_normal=normal, authored_distance=f32(distance), actual_along_normal=along, report=report)
    # A failed edit after a private command must publish neither command.
    bad = copy.deepcopy(params)
    bad['handles'][0]['motion']['distance'] = .2
    bad['solver']['max_displacement'] = 1e-5
    bad['solver']['max_error'] = 1e-7
    revision = s.rev
    s.apply('reject-direction', [dict(command='set_selection',name='form_must_not_publish',selection=dict(entities=[])),
        dict(command='apply_to_selection',name='fair_region',operation=dict(kind='subdivision_directional_handles',params=bad))],ok=False)
    assert s.rev == revision and s.mesh() == after
    s.call(dict(command='resolve',name='form_must_not_publish'),ok=False)
    evidence['atomic_rejection'] = True
    s.evidence['cheek_normal'] = evidence


def frame_fit(s, lip=False):
    before = s.mesh()
    if lip:
        name, prefixes, role = 'form_lip', [('lip_bands.band',16),('mouth_cavity.sides',16),('mouth_cavity.cap',4)], 'lip_bands.vertices.loop_2'
    else:
        name, prefixes, role = 'form_eyelid', [('right_eye_bands.band',16),('right_eye_socket.sides',16),('right_eye_socket.cap',4)], 'right_eye_bands.vertices.loop_2'
    selected = control.region(s,name,prefixes)
    rim = surface.ids(s,role,8,'vertex')
    vertex = max(rim,key=lambda v:before['vertices'][str(v)][2])
    sample = dict(control.sample_vertex(before,selected,vertex),barycentric=[.25,.5,.25])
    source = frames(s,before,[sample])[0]
    named = control.named_samples(s,name,[sample])[0]
    rotation = .025
    desired_normal = unit(rotate(source['normal'],source['tangent'],rotation))
    desired_tangent = unit(rotate(source['tangent'],desired_normal,.02)) if lip else None
    target_center = [v+([0.,.0003,0.][k] if lip else 0.) for k,v in enumerate(source['point'])]
    solver = dict(regularization=.01,iterations=256,tolerance=1e-4,max_displacement=.009,max_error=.0004)
    params = dict(frames=[dict(sample=named,normal=desired_normal,tangent=desired_tangent,center=target_center if lip else None)],
                  max_angle_radians=.012,solver=solver)
    report = s.surface(dict(kind='inspect_subdivision_frame_fit',selection=name,params=params))['result']['report']
    head.apply(s,name+'_frame',dict(kind='subdivision_frame_fit',params=params),name)
    after = s.snapshot(name+'-frame')
    final = frames(s,after,[sample])[0]
    normal_error = angle(final['normal'],desired_normal)
    tangent_error = angle(final['tangent'],desired_tangent) if lip else 0.
    center_error = math.dist(final['point'],target_center)
    assert normal_error < rotation and normal_error <= params['max_angle_radians']
    assert tangent_error <= params['max_angle_radians'] and center_error <= f32(solver['max_error'])
    assert abs(normal_error-report['normal_max_angle_radians']) < 1e-8
    if lip: assert abs(tangent_error-report['tangent_max_angle_radians']) < 1e-8
    assert abs(center_error-report['center_max_error']) < 2e-10
    evidence = invariant_audit(before,after,selected,[],solver,report['solver'])
    evidence.update(initial_normal_error=rotation,independent_normal_error=normal_error,
                    independent_tangent_error=tangent_error,independent_center_error=center_error,
                    source_frame=source,final_frame=final,desired_normal=desired_normal,
                    desired_tangent=desired_tangent,report=report)
    s.evidence[name+'_frame'] = evidence


def view_fit(s):
    before = s.mesh()
    selected,pins,samples = cheek_samples(s,before)
    initial = [f['point'] for f in frames(s,before,samples)]
    # An oblique orthographic view exercises coupling between world axes.
    right,up = [.8,.6,0.],[0.,0.,1.]
    depth = cross(right,up)
    view = dict(origin=[0.,0.,0.],right=right,up=up)
    points = [[dot(p,right)+.002,dot(p,up)-.001] for p in initial]
    named = control.named_samples(s,'form_view',samples)
    solver = dict(regularization=.01,iterations=256,tolerance=1e-4,max_displacement=.012,max_error=.0004)
    params = dict(view=view,points=points,closed=False,samples=[dict(sample=a,at=float(i)) for i,a in enumerate(named)],
                  max_depth_displacement=.0002,solver=solver)
    report = s.surface(dict(kind='inspect_subdivision_view_contour_fit',selection='fair_region',pins='fair_landmark',params=params))['result']['report']
    head.apply(s,'cheek_view',dict(kind='subdivision_view_contour_fit',pins='fair_landmark',params=params),'fair_region')
    after = s.snapshot('cheek-view-contour')
    actual = [f['point'] for f in frames(s,after,samples)]
    errors = [math.dist([dot(p,right),dot(p,up)],q) for p,q in zip(actual,points)]
    depths = [abs(dot(sub(after['vertices'][v],p),depth)) for v,p in before['vertices'].items()]
    depths += [abs(dot(sub(p,q),depth)) for p,q in zip(actual,initial)]
    rms = math.sqrt(sum(e*e for e in errors)/len(errors))
    assert max(errors) <= f32(solver['max_error']) and max(depths) <= params['max_depth_displacement']
    assert abs(max(errors)-report['projected_target_max_error']) < 2e-10
    assert abs(rms-report['projected_target_rms_error']) < 2e-10
    assert abs(max(depths)-report['max_depth_displacement']) < 2e-10
    evidence = invariant_audit(before,after,selected,pins,solver,report['solver'])
    evidence.update(independent_projected_max_error=max(errors),independent_projected_rms_error=rms,
                    independent_max_depth_displacement=max(depths),view=view,report=report)
    s.evidence['cheek_view'] = evidence


def run(binary,output,reference,source):
    s = Session(binary,output,reference,source)
    try:
        for operation in ('subdivision_directional_handles','subdivision_frame_fit','subdivision_view_contour_fit'):
            s.call(dict(command='describe_operation',operation=operation))
        before = s.snapshot('before-form-cage')
        poles = [surface.ids(s,f'corner_route.vertices.pole_{v}',1,'vertex')[0] for v in (3,5)]
        row = surface.ids(s,'row_profile.vertices.row',6,'vertex')
        controls = shape.pose_controls(s,before,poles)
        before_path = s.checkpoint('before-form-cage')
        directional(s)
        frame_fit(s)
        frame_fit(s,lip=True)
        view_fit(s)
        after = s.snapshot('after-form-cage')
        after_path = s.checkpoint('after-form-cage')
        selected = surface.ids(s,'fair_region',25)
        scale = shape.bending(before,selected)[1]
        for stage,path,cage in [('before',before_path,before),('after',after_path,after)]:
            shape.pose_set(s,path,stage,cage,controls,row,poles,selected,scale)
        s.evidence['native_pose_continuation'] = 'exact cage reload; frozen partial-blink/smile controls before and after'
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    args = parser.parse_args()
    output,binary = args.out.resolve(),args.binary.resolve()
    output.mkdir(parents=True,exist_ok=False)
    source = output/'source.native.json'
    source.write_bytes(gzip.decompress(FIXTURE.read_bytes()))
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    modes = ('reference','gpu') if args.mode=='both' else (args.mode,)
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        tasks = [pool.submit(run,binary,output/mode,mode=='reference',source) for mode in modes]
        for task in tasks:task.result()
    comparison = {}
    if args.mode=='both':
        for pattern,key in [('*-mesh.json','exact_mesh_pairs'),('*.glb','byte_identical_glb_pairs')]:
            files = list((output/'reference').glob(pattern))
            assert {p.name for p in files} == {p.name for p in (output/'gpu').glob(pattern)}
            for p in files:assert p.read_bytes() == (output/'gpu'/p.name).read_bytes(),p.name
            comparison[key] = len(files)
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
    driver.save(output/'summary.json',dict(status='pass',binary_sha256=digest,comparison=comparison,
        fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        helper_sha256={str(Path(m.__file__).relative_to(ROOT)):hashlib.sha256(Path(m.__file__).read_bytes()).hexdigest()
                       for m in (control,shape,shape.detail,local,surface,previous,head,driver)}))


if __name__ == '__main__':
    main()
