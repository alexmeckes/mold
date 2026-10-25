#!/usr/bin/env python3
"""Verify local quad detail and facial deformation with fresh, frozen-binary runs."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('local_contours', ROOT/'scripts/verify_local_quad_contours.py')
local = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(local)
surface, head, driver, previous = local.surface, local.head, local.driver, local.previous


def base(s):
    chart = local.base(s)
    mesh = s.mesh()
    # Spherize is radial: ratios recover the authored front-face grid chart.
    # Resolve live IDs from this revision, never from a generated-ID constant.
    def cell(p):
        if p[1] <= 0:
            return None
        x, z = p[0]/p[1]*6, p[2]/p[1]*6
        if abs(x-round(x)) > 2e-5 or abs(z-round(z)) > 2e-5:
            return None
        return round(x), round(z)
    front = {cell(p): int(v) for v, p in mesh['vertices'].items()
             if cell(p) is not None and abs(cell(p)[0]) < 6 and abs(cell(p)[1]) < 6}
    support = [int(f) for f, face in mesh['faces'].items()
               if all(cell(mesh['vertices'][str(v)]) is not None and
                      2 <= cell(mesh['vertices'][str(v)])[0] <= 4 and
                      4 <= cell(mesh['vertices'][str(v)])[1] <= 5 for v in face['vertices'])]
    assert len(support) == 2
    local.named(s, 'eyelid_support', support, 'face')
    return chart, front


def generated_removal(s, chart):
    before = s.mesh()
    selected = surface.ids(s, 'cheek', 20)
    boundary = previous.boundary(before, selected)
    row = [chart[(i,2)] for i in range(1,5)]
    params = dict(boundary_anchor=before['vertices'][str(chart[(0,0)])],
                  anchor_tolerance=1e-5, row=[before['vertices'][str(v)] for v in row],
                  iterations=512, tolerance=1e-5, max_distance=.05)
    head.apply(s, 'cheek_termination', dict(kind='solved_partial_quad_strip_remove', params=params), 'cheek')
    after = s.snapshot('generated-cheek-termination')
    for v in boundary:
        assert after['vertices'][str(v)] == before['vertices'][str(v)]
    assert all(str(v) not in after['vertices'] for v in row)
    for f in set(before['faces'])-set(map(str,selected)):
        assert before['faces'][f] == after['faces'][f]
    for role, count in [('patch',18), ('core',1), ('transition_start',10), ('transition_end',7)]:
        surface.ids(s, 'cheek_termination.'+role, count)
    s.evidence['generated_removal'] = dict(source_patch_faces=20, replacement_faces=18,
        removed_row_vertices=4, fixed_boundary_vertices=len(boundary), max_distance=.05,
        **surface.audit_fields(before,after,selected), **head.closed(after,len(before['faces'])-2))


def insert_eyelid(s):
    before = s.mesh()
    selected = surface.ids(s, 'eyelid_support', 2)
    faces = [before['faces'][str(f)]['vertices'] for f in selected]
    shared = set(faces[0]) & set(faces[1])
    assert len(shared) == 2
    a, b = sorted(shared, key=lambda v: before['vertices'][str(v)][2])
    forward = next(q for q in faces if any(q[i] == a and q[(i+1)%4] == b for i in range(4)))
    backward = next(q for q in faces if any(q[i] == b and q[(i+1)%4] == a for i in range(4)))
    c, e = forward[(forward.index(a)+2)%4], backward[(backward.index(b)+2)%4]
    points = [before['vertices'][str(v)] for v in (a,b,c,e)]
    expected = [[sum(w*p[k] for w,p in zip(weights,points))/8 for k in range(3)]
                for weights in ([3,1,3,1],[1,3,1,3])]
    params = dict(boundary_anchor=points[0],anchor_tolerance=1e-5,max_distance=.03)
    head.apply(s, 'eyelid_row', dict(kind='solved_partial_quad_strip_insert',params=params), 'eyelid_support')
    after = s.snapshot('eyelid-row-inserted')
    interiors = surface.ids(s, 'eyelid_row.vertices.interior', 2, 'vertex')
    error = max(min(math.dist(p,after['vertices'][str(v)]) for v in interiors) for p in expected)
    assert error < 2e-7
    for v,p in before['vertices'].items():
        assert after['vertices'][v] == p
    for f in set(before['faces'])-set(map(str,selected)):
        assert before['faces'][f] == after['faces'][f]
    for role, count in [('patch',4), ('core',2), ('transition_start',1), ('transition_end',1)]:
        surface.ids(s, 'eyelid_row.'+role, count)
    for v in interiors:
        assert sum(v in edge['vertices'] for edge in after['edges'].values()) == 3
    s.evidence['insertion'] = dict(source_patch_faces=2,replacement_faces=4,
        fixed_source_vertices=len(before['vertices']),maximum_harmonic_stencil_error=error,
        **surface.audit_fields(before,after,selected),**head.closed(after,len(before['faces'])+2))
    revision = s.rev
    bad = dict(kind='solved_partial_quad_strip_insert', params=dict(params,max_distance=0))
    rejected = s.apply('reject_invalid_insertion',[dict(command='apply_to_selection',
        name='eyelid_row.core',operation=bad)],ok=False)
    assert rejected['revision'] == revision and s.mesh() == after
    s.evidence['insertion']['atomic_rejection'] = True


def relocate_corner(s, front):
    before = s.mesh()
    anchor = before['vertices'][str(front[(-1,-1)])]
    moved = front[(-2,-1)]
    p = before['vertices'][str(moved)]
    neighbor = before['vertices'][str(front[(-2,-2)])]
    offset = [-(q-r)*.15 for q,r in zip(neighbor,p)]
    head.apply(s, 'corner_flow',dict(kind='solved_quad_junction',params=dict(
        boundary_anchor=anchor,anchor_tolerance=1e-5,topology=dict(kind='horizontal_pole_quartet'),
        iterations=1024,tolerance=1e-5)), 'mouth_corner')
    # Shape the neighboring rim before relocating its pole. This deliberate small
    # cage adjustment makes the chosen one-step hexagon strictly convex.
    before = s.mesh()
    weights = {int(v): float(int(v) == moved) for v in before['vertices']}
    masked_move(s, 'corner_rim_shape', weights, offset)
    before = s.snapshot('corner-before-relocation')
    degree = {int(v): sum(int(v) in e['vertices'] for e in before['edges'].values())
              for v in before['vertices']}
    candidates = []
    for key, edge in before['edges'].items():
        old = edge['vertices']
        if moved not in old or sorted(degree[v] for v in old) != [4,5]:
            continue
        owners = [f for f,face in before['faces'].items()
                  if any(set(pair) == set(old) for pair in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1]))]
        assert len(owners) == 2
        ring = previous.boundary(before,list(map(int,owners)))
        ring = ring[ring.index(old[0]):]+ring[:ring.index(old[0])]
        assert ring[3] == old[1]
        for rotation in (1,2):
            new = [ring[rotation],ring[rotation+3]]
            if sorted(degree[v] for v in new) == [3,4]:
                candidates.append((int(key),rotation,owners,old,new))
    assert len(candidates) == 1, candidates
    edge,rotation,owners,old,new = candidates[0]
    local.named(s,'corner_pole_edge',[edge],'edge')
    head.apply(s,'corner_relocated',dict(kind='quad_pole_relocate',rotation=rotation,max_distance=.03),'corner_pole_edge')
    after = s.snapshot('corner-poles-relocated')
    assert before['vertices'] == after['vertices']
    old_poles = [v for v in old+new if degree[v] in (3,5)]
    for v in old_poles:
        assert sum(v in e['vertices'] for e in after['edges'].values()) == 4
    for valence in (3,5):
        pole = surface.ids(s,f'corner_relocated.vertices.pole_{valence}',1,'vertex')[0]
        assert degree[pole] == 4
        assert sum(pole in e['vertices'] for e in after['edges'].values()) == valence
    for f in set(before['faces'])-set(owners):
        assert before['faces'][f] == after['faces'][f]
    s.evidence['pole_relocation'] = dict(retired_poles_regular=2,new_poles=[3,5],
        fixed_vertices=len(before['vertices']),rotation=rotation,max_distance=.03,
        **surface.audit_fields(before,after,list(map(int,owners))),**head.closed(after,len(before['faces'])))


def masked_move(s, label, weights, offset):
    """An authored discrete mask, with independent represented-position checks."""
    before = s.mesh()
    assert weights and any(weight > 0 for weight in weights.values())
    assert set(weights) == set(map(int, before['vertices']))
    groups = {}
    for vertex, weight in weights.items():
        assert 0 <= weight <= 1
        groups.setdefault(weight, []).append(vertex)
    vertices = sorted(weights)
    seed = next(v for v in vertices if weights[v] > 0)
    controls = [(label+'_vertices', vertices), (label+'_seed', [seed])]
    controls += [(label+f'_weight_{i}', group) for i, group in enumerate(groups.values())]
    s.apply(label+'_controls', [dict(command='set_selection', name=name,
        selection=dict(entities=[dict(kind='vertex', id=v) for v in group])) for name, group in controls])
    head.apply(s, label, dict(kind='character_shape', seeds=label+'_seed',
        masks=[dict(selection=label+f'_weight_{i}', weight=w) for i, w in enumerate(groups)],
        params=dict(kind='masked_transform', center=[0,0,0], matrix=driver.IDENTITY,
                    offset=offset, radius=10., falloff='constant')), label+'_vertices')
    after = s.mesh()
    assert before['faces'] == after['faces'] and before['edges'] == after['edges']
    assert before['game_attributes'] == after['game_attributes']
    maximum_error = 0.
    for vertex, weight in weights.items():
        old, new = before['vertices'][str(vertex)], after['vertices'][str(vertex)]
        if weight == 0:
            assert old == new
        target = [old[k]+weight*offset[k] for k in range(3)]
        maximum_error = max(maximum_error, math.dist(target, new))
    assert maximum_error < 2e-7, maximum_error
    return dict(maximum_target_error=maximum_error,
                fixed_zero_weight_vertices=sum(w == 0 for w in weights.values()))


def rim_groups(mesh, vertices):
    center = [sum(mesh['vertices'][str(v)][k] for v in vertices)/len(vertices) for k in range(3)]
    half_height = (max(mesh['vertices'][str(v)][2] for v in vertices)-
                   min(mesh['vertices'][str(v)][2] for v in vertices))/2
    upper = [v for v in vertices if mesh['vertices'][str(v)][2] > center[2]+half_height*.4]
    lower = [v for v in vertices if mesh['vertices'][str(v)][2] < center[2]-half_height*.4]
    assert upper and lower and half_height > .01
    return center, half_height, upper, lower


def gap(mesh, upper, lower):
    return (sum(mesh['vertices'][str(v)][2] for v in upper)/len(upper)-
            sum(mesh['vertices'][str(v)][2] for v in lower)/len(lower))


def blink(s):
    before = s.mesh()
    rim = surface.ids(s, 'right_eye_bands.vertices.loop_2', 8, 'vertex')
    center, height, upper, lower = rim_groups(before, rim)
    width = max(abs(before['vertices'][str(v)][0]-center[0]) for v in rim)
    weights = {}
    for key, p in before['vertices'].items():
        # Finite support follows the eye neighborhood; quantization is authored
        # mask resolution, not a relaxation of the engine's precision checks.
        lateral = max(0., 1.-max(0., abs(p[0]-center[0])-width)/(width*.9))
        depth = max(0., 1.-abs(p[1]-center[1])/.15)
        vertical = max(0., min(1., (p[2]-center[2])/height))
        vertical *= max(0., 1.-max(0., p[2]-center[2]-height)/(height*1.5))
        weights[int(key)] = round(8*lateral*depth*vertical)/8
    # A dyadic authored displacement keeps the targets representable even at
    # the thin triangles next to the new support row; precision stays unchanged.
    report = masked_move(s, 'blink', weights, [0,0,-1/64])
    after = s.snapshot('blink-cage')
    inserted = surface.ids(s, 'eyelid_row.vertices.interior', 2, 'vertex')
    inserted_motion = [math.dist(before['vertices'][str(v)],after['vertices'][str(v)]) for v in inserted]
    assert min(inserted_motion) > 1e-5
    report['inserted_support_motion'] = inserted_motion
    assert gap(after, upper, lower) < gap(before, upper, lower)-height*.05
    report.update(opening_before=gap(before, upper, lower), opening_after=gap(after, upper, lower),
                  **head.closed(after, len(before['faces'])))
    s.evidence['blink'] = report


def smile(s):
    before = s.mesh()
    rim = surface.ids(s, 'lip_bands.vertices.loop_2', 8, 'vertex')
    center, height, _, _ = rim_groups(before, rim)
    width = max(abs(before['vertices'][str(v)][0]-center[0]) for v in rim)
    corners = [v for v in rim if abs(before['vertices'][str(v)][0]-center[0]) > width*.8]
    assert len(corners) >= 2
    weights = {}
    for key, p in before['vertices'].items():
        lateral = max(0., 1.-abs(abs(p[0]-center[0])-width)/(width*3.))
        vertical = max(0., 1.-abs(p[2]-center[2])/(height*2.5))
        depth = max(0., 1.-abs(p[1]-center[1])/.2)
        weights[int(key)] = round(8*lateral*vertical*depth)/8
    report = masked_move(s, 'smile', weights, [0,0,.012])
    after = s.snapshot('smile-cage')
    relocated = [surface.ids(s,f'corner_relocated.vertices.pole_{valence}',1,'vertex')[0] for valence in (3,5)]
    pole_motion = [math.dist(before['vertices'][str(v)],after['vertices'][str(v)]) for v in relocated]
    assert min(pole_motion) > 1e-5, pole_motion
    report['relocated_pole_motion'] = pole_motion
    lift = sum(after['vertices'][str(v)][2]-before['vertices'][str(v)][2] for v in corners)/len(corners)
    assert lift > .004
    report.update(mean_corner_lift=lift, **head.closed(after,len(before['faces'])))
    s.evidence['smile'] = report


def smooth_export(s, label):
    before = s.mesh()
    head.all_faces(s, label+'_target', len(before['faces']))
    head.apply(s, label, dict(kind='subdivide'), label+'_target')
    after = s.snapshot(label)
    s.evidence[label] = dict(maximum_retained_stencil_error=head.catmull_clark_retained_error(before, after),
                            **head.closed(after,4*len(before['faces'])))
    s.export(label)


def run(binary, output, reference):
    s = local.Session(binary,output,reference)
    try:
        for operation in ('partial_quad_strip_insert','solved_partial_quad_strip_insert',
                          'solved_partial_quad_strip_remove','quad_pole_relocate'):
            s.call(dict(command='describe_operation',operation=operation))
        chart, front = base(s)
        relocate_corner(s,front)
        generated_removal(s,chart)
        insert_eyelid(s)
        local.lip_fit(s)
        cage = s.snapshot('face-cage')
        s.export('face-cage')
        checkpoint = str(output/'face-cage.native.json')
        s.call(dict(command='load',expected_revision=s.rev,path=checkpoint))
        assert s.mesh() == cage
        s.evidence['native_reload_exact'] = True
        smooth_export(s,'neutral-smooth')
        s.call(dict(command='load',expected_revision=s.rev,path=checkpoint))
        assert s.mesh() == cage
        blink(s)
        s.export('blink-cage')
        smooth_export(s,'blink-smooth')
        s.call(dict(command='load',expected_revision=s.rev,path=checkpoint))
        assert s.mesh() == cage
        smile(s)
        s.export('smile-cage')
        smooth_export(s,'smile-smooth')
        return cage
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
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    modes = ('reference','gpu') if args.mode == 'both' else (args.mode,)
    # Independent sessions own their subprocesses and output directories. These
    # are correctness runs; concurrent wall times are not performance evidence.
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending = {mode:pool.submit(run,binary,output/mode,mode=='reference') for mode in modes}
        results = {mode:future.result() for mode,future in pending.items()}
    comparison = None
    if args.mode == 'both':
        assert results['reference'] == results['gpu']
        counts = {}
        for pattern in ('*-mesh.json','*.glb'):
            paths = list((output/'reference').glob(pattern))
            assert {p.name for p in paths} == {p.name for p in (output/'gpu').glob(pattern)}
            for p in paths:
                assert p.read_bytes() == (output/'gpu'/p.name).read_bytes(),p.name
            counts[pattern] = len(paths)
        comparison = dict(exact_mesh_pairs=counts['*-mesh.json'],byte_identical_glb_pairs=counts['*.glb'])
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
    driver.save(output/'summary.json',dict(status='pass',binary_sha256=digest,
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        helper_sha256={str(Path(m.__file__).relative_to(ROOT)):hashlib.sha256(Path(m.__file__).read_bytes()).hexdigest()
                       for m in (local,surface,previous,head,driver)},comparison=comparison,
        checks={mode:json.loads((output/mode/'evidence.json').read_text()) for mode in results}))
    print(json.dumps(dict(output=str(output),comparison=comparison)))


if __name__ == '__main__':
    main()
