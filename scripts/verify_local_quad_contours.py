#!/usr/bin/env python3
"""Verify local quad editing on one connected face cage, using fresh outputs."""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('surface_following', ROOT/'scripts/verify_surface_following.py')
surface = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(surface)
head, driver, previous = surface.head, surface.driver, surface.previous


class Session(surface.Session):
    def export(self, label):
        # Native cage preserves the exact mesh via batched replay; this creates
        # distinct history rather than purporting to compact existing history.
        if label == 'face-cage':
            replay = driver.Session(self.binary, self.out/'cage-replay', self.reference)
            try:
                replay.apply('batched-cage', self.commands)
                assert replay.mesh() == self.mesh()
                replay.call(dict(command='save', path=str(self.out/f'{label}.native.json')))
                replay.evidence['exact_cage_replay'] = True
            finally:
                replay.finish()
        for command, suffix in [('view', 'html'), ('export_glb', 'glb')]:
            self.call(dict(command=command, path=str(self.out/f'{label}.{suffix}')))


def named(s, name, values, kind):
    assert values and len(values) == len(set(values))
    s.apply(name, [dict(command='set_selection', name=name,
        selection=dict(entities=[dict(kind=kind, id=v) for v in values]))])
    head.named(s, name, len(values), kind)


def base(s):
    head.apply(s, 'box', head.op('primitive', kind='box', size=[2, 2, 2]))
    head.all_faces(s, 'cube', 6)
    head.apply(s, 'grid', dict(kind='subdivide_faces', segments=12), 'cube')
    head.all_faces(s, 'grid_faces', 864)
    head.apply(s, 'diagonals', dict(kind='set_quad_diagonal', diagonal='zero_two'), 'grid_faces')
    patches = [('left_eye', -4, -2, 2, 4), ('right_eye', 2, 4, 2, 4),
               ('nose', -1, 1, 0, 2), ('lips', -1, 1, -3, -1),
               ('mouth_corner', -5, -1, -5, -1), ('cheek', 1, 5, -5, 0)]
    for name, x0, x1, z0, z1 in patches:
        previous.select_faces(s, name, [x0/6-1e-6, 1-1e-6, z0/6-1e-6],
                              [x1/6+1e-6, 1+1e-6, z1/6+1e-6], (x1-x0)*(z1-z0))
    source = s.mesh()
    # Keep only coordinate correspondence from the current revision, not durable IDs.
    cheek_faces = surface.ids(s, 'cheek', 20)
    cheek_vertices = {v for f in cheek_faces for v in source['faces'][str(f)]['vertices']}
    chart = {(round((source['vertices'][str(v)][2]+5/6)*6),
              round((source['vertices'][str(v)][0]-1/6)*6)): v for v in cheek_vertices}
    s.select('all_vertices', dict(kind='vertex_bounds', min=[-2]*3, max=[2]*3), 866)
    head.apply(s, 'round', dict(kind='spherize', center=[0, 0, 0], radii=[.85, .75, .95], strength=1.), 'all_vertices')
    head.apply(s, 'smooth_shading', dict(kind='set_face_shading', shading='smooth'), 'grid_faces')
    head.apply(s, 'uv1', dict(kind='game', edit=dict(kind='project_uv', projection=dict(kind='planar', origin=[0,0,0], u=[.25,0,0], v=[0,0,.25]), channel=1)), 'grid_faces')
    head.apply(s, 'colors', dict(kind='game', edit=dict(kind='set_colors', rgba=[.2,.4,.6,1.])), 'grid_faces')
    mesh = s.snapshot('base')
    s.evidence['base'] = head.closed(mesh, 864)
    return chart


def solve_corner(s):
    before = s.mesh()
    selected = surface.ids(s, 'mouth_corner', 16)
    boundary = previous.boundary(before, selected)
    anchor = before['vertices'][str(boundary[0])]
    params = dict(boundary_anchor=anchor, anchor_tolerance=1e-5,
                  topology=dict(kind='horizontal_pole_quartet'), iterations=1024, tolerance=1e-5)
    head.apply(s, 'corner_flow', dict(kind='solved_quad_junction', params=params), 'mouth_corner')
    after = s.snapshot('corner-flow')
    for v in boundary:
        assert after['vertices'][str(v)] == before['vertices'][str(v)]
    poles = {}
    for valence in (3, 5):
        ids = surface.ids(s, f'corner_flow.vertices.poles_{valence}', 2, 'vertex')
        for v in ids:
            assert sum(v in e['vertices'] for e in after['edges'].values()) == valence
        poles[str(valence)] = len(ids)
    for f in set(before['faces'])-set(map(str, selected)):
        assert before['faces'][f] == after['faces'][f]
    s.evidence['corner_flow'] = dict(poles=poles, fixed_boundary_vertices=len(boundary),
                                   **surface.audit_fields(before, after, selected), **head.closed(after, 864))


def lip_fit(s):
    for name in ('left_eye', 'right_eye', 'lips'):
        surface.prepare_contour(s, name, name+'_outline', 1)
    surface.normal_extrude(s, 'nose', 'nose_feature', .1, .8)
    for name in ('left_eye', 'right_eye'):
        cap = surface.width_inset(s, name, name+'_bands', 1, [(.008, .008), (.02, -.01)])
        surface.normal_extrude(s, cap, name+'_socket', -.025)
    cap = surface.width_inset(s, 'lips', 'lip_bands', 1, [(.006, .009), (.018, -.006)])
    before = s.mesh()
    selected = surface.ids(s, cap, 4)
    ring = previous.boundary(before, selected)
    # The three highest rim vertices form the upper lip arc. Resolve current
    # edges from those live positions, count check, then edit at that revision.
    upper = sorted(ring, key=lambda v: before['vertices'][str(v)][2], reverse=True)[:3]
    upper.sort(key=lambda v: before['vertices'][str(v)][0])
    pairs = {frozenset(pair) for pair in zip(upper, upper[1:])}
    edges = [int(e) for e, value in before['edges'].items() if frozenset(value['vertices']) in pairs]
    assert len(edges) == 2
    named(s, 'lip_arc', edges, 'edge')
    region = sorted({v for f in selected for v in before['faces'][str(f)]['vertices']})
    named(s, 'lip_region', region, 'vertex')
    anchors = [before['vertices'][str(v)] for v in upper]
    points = [list(p) for p in anchors]
    points[1][2] -= .008
    operation = dict(kind='fit_edge_chain', points=points,
        landmarks=[dict(source=p, point_index=i, pinned=i in (0,2)) for i,p in enumerate(anchors)],
        strength=1., deformation=dict(vertices='lip_region', params=dict(iterations=256,tolerance=1e-4)))
    head.apply(s, 'lip_arc_fit', operation, 'lip_arc')
    after = s.snapshot('lip-arc-fit')
    assert before['faces'] == after['faces'] and before['edges'] == after['edges']
    assert before['game_attributes'] == after['game_attributes']
    for v in set(before['vertices'])-set(map(str, region)):
        assert before['vertices'][v] == after['vertices'][v]
    for v in (upper[0], upper[-1]):
        assert before['vertices'][str(v)] == after['vertices'][str(v)]
    error = max(math.dist(after['vertices'][str(v)],p) for v,p in zip(upper,points))
    free_motion = max(math.dist(after['vertices'][str(v)],before['vertices'][str(v)]) for v in region if v not in upper)
    assert error < 2e-7 and free_motion > 1e-6
    # Expected failure must leave the complete document usable and mesh exact.
    bad = dict(operation, points=[list(p) for p in points]); bad['points'][0][0] += .01
    revision = s.rev
    rejected = s.apply('reject_moving_endpoint', [dict(command='apply_to_selection', name='lip_arc', operation=bad)], ok=False)
    assert rejected['revision'] == revision and s.mesh() == after
    s.evidence['lip_fit'] = dict(maximum_target_error=error, free_neighbor_motion=free_motion, endpoint_pins=2,
                                atomic_rejection=True, **head.closed(after,len(before['faces'])))
    surface.normal_extrude(s, cap, 'mouth_cavity', -.06, 1., 2)


def partial_strip(s, chart):
    before = s.mesh()
    selected = surface.ids(s, 'cheek', 20)
    boundary = previous.boundary(before, selected)
    params = json.loads((ROOT/'docs/examples/partial-strip-params.json').read_text())
    def lift(p):
        u, v = p[:2]
        if u == round(u) and v == round(v):
            return before['vertices'][str(chart[(int(u), int(v))])]
        x, y = min(4, int(u)), min(3, int(v))
        a, b = u-x, v-y
        corners = [before['vertices'][str(chart[q])] for q in
                   [(x,y), (x+1,y), (x+1,y+1), (x,y+1)]]
        weights = [(1-a)*(1-b), a*(1-b), a*b, (1-a)*b]
        return [sum(w*q[k] for w,q in zip(weights,corners)) for k in range(3)]
    params['row'] = [lift(p) for p in params['row']]
    params['patch']['boundary_anchor'] = lift([0,0,0])
    params['patch']['interior_points'] = [lift(p) for p in params['patch']['interior_points']]
    params['patch']['max_distance'] = .05
    row = [chart[(i,2)] for i in range(1,5)]
    head.apply(s, 'cheek_row_removed', dict(kind='partial_quad_strip_remove', params=params), 'cheek')
    after = s.snapshot('cheek-row-removed')
    for v in boundary:
        assert after['vertices'][str(v)] == before['vertices'][str(v)]
    assert all(str(v) not in after['vertices'] for v in row)
    for f in set(before['faces'])-set(map(str,selected)):
        assert before['faces'][f] == after['faces'][f]
    surface.ids(s,'cheek_row_removed.core',1)
    surface.ids(s,'cheek_row_removed.transition_start',10)
    surface.ids(s,'cheek_row_removed.transition_end',7)
    s.evidence['partial_strip'] = dict(source_patch_faces=20, replacement_faces=18,
        removed_row_vertices=4, fixed_boundary_vertices=len(boundary), max_distance=.05,
        **surface.audit_fields(before,after,selected), **head.closed(after,len(before['faces'])-2))



def open_jaw(s):
    before = s.mesh()
    rim = surface.ids(s, 'lip_bands.vertices.loop_2', 8, 'vertex')
    middle = sum(before['vertices'][str(v)][2] for v in rim)/len(rim)
    lower = [v for v in rim if before['vertices'][str(v)][2] < middle-.02]
    upper = [v for v in rim if before['vertices'][str(v)][2] > middle+.02]
    assert lower and upper
    vertices = sorted(map(int,before['vertices']))
    groups = {}
    for v in vertices:
        # Authored, discrete weights keep meaningful movements representable;
        # no tiny smooth-falloff tail or changed engine precision threshold.
        level = round(8*max(0.,min(1.,(middle-before['vertices'][str(v)][2])/.30)))
        groups.setdefault(level,[]).append(v)
    selections = [('jaw_vertices',vertices),('jaw_seeds',lower)]+[(f'jaw_weight_{k}',v) for k,v in groups.items()]
    s.apply('jaw_controls',[dict(command='set_selection',name=name,
        selection=dict(entities=[dict(kind='vertex',id=v) for v in group])) for name,group in selections])
    head.apply(s,'open_jaw',dict(kind='character_shape',seeds='jaw_seeds',
        masks=[dict(selection=f'jaw_weight_{k}',weight=k/8) for k in groups],
        params=dict(kind='masked_transform',center=[0,0,0],matrix=driver.IDENTITY,
                    offset=[0,0,-.055],radius=10.,falloff='constant')),'jaw_vertices')
    after=s.snapshot('jaw-open-cage')
    assert before['faces']==after['faces'] and before['edges']==after['edges']
    assert before['game_attributes']==after['game_attributes']
    for v in groups[0]:assert before['vertices'][str(v)]==after['vertices'][str(v)]
    def opening(mesh):
        return sum(mesh['vertices'][str(v)][2] for v in upper)/len(upper)-sum(mesh['vertices'][str(v)][2] for v in lower)/len(lower)
    assert opening(after)>opening(before)+.01
    s.evidence['jaw_open']=dict(opening_before=opening(before),opening_after=opening(after),
        fixed_zero_weight_vertices=len(groups[0]),**head.closed(after,len(before['faces'])))


def run(binary, output, reference):
    s = Session(binary, output, reference)
    try:
        for operation in ('fit_edge_chain', 'solved_quad_junction', 'partial_quad_strip_remove'):
            s.call(dict(command='describe_operation', operation=operation))
        chart = base(s)
        solve_corner(s)
        partial_strip(s, chart)
        lip_fit(s)
        cage = s.snapshot('face-cage')
        s.export('face-cage')
        s.call(dict(command='load', expected_revision=s.rev, path=str(output/'face-cage.native.json')))
        assert s.mesh() == cage
        s.evidence['native_reload_exact'] = True
        open_jaw(s)
        s.export('jaw-open-cage')
        deformed = s.mesh()
        # One level keeps this deliberately denser source comfortably bounded.
        head.all_faces(s, 'smooth_target', len(deformed['faces']))
        head.apply(s, 'smooth', dict(kind='subdivide'), 'smooth_target')
        smooth = s.snapshot('face-smooth')
        s.evidence['subdivision'] = dict(maximum_retained_stencil_error=head.catmull_clark_retained_error(deformed,smooth),
                                         **head.closed(smooth,4*len(deformed['faces'])))
        s.export('face-smooth')
        return dict(cage=cage, deformed=deformed, smooth=smooth)
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--mode', choices=('reference','gpu','both'), default='both')
    args = parser.parse_args()
    output,binary=args.out.resolve(),args.binary.resolve()
    output.mkdir(parents=True,exist_ok=False)
    digest=hashlib.sha256(binary.read_bytes()).hexdigest()
    results={mode:run(binary,output/mode,mode=='reference')
             for mode in (('reference','gpu') if args.mode=='both' else (args.mode,))}
    comparison=None
    if args.mode=='both':
        assert results['reference']==results['gpu']
        counts={}
        for pattern in ('*-mesh.json','*.glb'):
            paths=list((output/'reference').glob(pattern))
            assert {p.name for p in paths}=={p.name for p in (output/'gpu').glob(pattern)}
            for p in paths:assert p.read_bytes()==(output/'gpu'/p.name).read_bytes(),p.name
            counts[pattern]=len(paths)
        comparison=dict(exact_mesh_pairs=counts['*-mesh.json'],byte_identical_glb_pairs=counts['*.glb'])
    assert hashlib.sha256(binary.read_bytes()).hexdigest()==digest
    driver.save(output/'summary.json',dict(status='pass',
        binary_sha256=digest,driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        helper_sha256={str(Path(m.__file__).relative_to(ROOT)):hashlib.sha256(Path(m.__file__).read_bytes()).hexdigest() for m in (surface,previous,head,driver)},
        comparison=comparison,checks={m:json.loads((output/m/'evidence.json').read_text()) for m in results}))
    print(json.dumps(dict(output=str(output),comparison=comparison)))

if __name__=='__main__':main()
