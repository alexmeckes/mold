#!/usr/bin/env python3
"""Connected support-row, pole-route and finite-subdivision fairing acceptance."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import copy
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('local_detail', ROOT/'scripts/verify_local_quad_detail.py')
detail = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(detail)
local, surface, head, driver, previous = detail.local, detail.surface, detail.head, detail.driver, detail.previous
GRID_HALF = 6


class Session(local.Session):
    def checkpoint(self, label):
        replay = driver.Session(self.binary, self.out/(label+'-replay'), self.reference)
        try:
            replay.apply('batched-cage', self.commands)
            assert replay.mesh() == self.mesh()
            path = self.out/(label+'.native.json')
            replay.call(dict(command='save', path=str(path)))
            replay.evidence['exact_cage_replay'] = True
            return path
        finally:
            replay.finish()


def base(s):
    head.apply(s,'box',head.op('primitive',kind='box',size=[2,2,2]))
    head.all_faces(s,'cube',6)
    head.apply(s,'grid',dict(kind='subdivide_faces',segments=2*GRID_HALF),'cube')
    count=6*(2*GRID_HALF)**2
    head.all_faces(s,'grid_faces',count)
    head.apply(s,'diagonals',dict(kind='set_quad_diagonal',diagonal='zero_two'),'grid_faces')
    for name,x0,x1,z0,z1 in [('left_eye',-4,-2,2,4),('right_eye',2,4,2,4),
                             ('nose',-1,1,0,2),('lips',-1,1,-3,-1)]:
        previous.select_faces(s,name,[x0/GRID_HALF-1e-6,1-1e-6,z0/GRID_HALF-1e-6],
                              [x1/GRID_HALF+1e-6,1+1e-6,z1/GRID_HALF+1e-6],4)
    s.select('all_vertices',dict(kind='vertex_bounds',min=[-2]*3,max=[2]*3),count+2)
    head.apply(s,'round',dict(kind='spherize',center=[0,0,0],radii=[.85,.75,.95],strength=1.),'all_vertices')
    head.apply(s,'smooth_shading',dict(kind='set_face_shading',shading='smooth'),'grid_faces')
    head.apply(s,'uv0',dict(kind='game',edit=dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[.25,0,0],v=[0,0,.25]),channel=0)),'grid_faces')
    head.apply(s,'uv1',dict(kind='game',edit=dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[.25,0,0],v=[0,0,.25]),channel=1)),'grid_faces')
    head.apply(s,'colors',dict(kind='game',edit=dict(kind='set_colors',rgba=[.2,.4,.6,1.])),'grid_faces')
    s.evidence['base']=head.closed(s.snapshot('base'),count)


def configure_base(s):
    mesh = s.mesh()
    def cell(p):
        if p[1] <= 0:
            return None
        x, z = p[0]/p[1]*GRID_HALF, p[2]/p[1]*GRID_HALF
        if abs(x-round(x)) > 2e-5 or abs(z-round(z)) > 2e-5 or max(abs(x),abs(z)) > GRID_HALF+1e-5:
            return None
        return round(x),round(z)
    front = {cell(p):int(v) for v,p in mesh['vertices'].items() if cell(p) is not None}
    for name,x0,x1,z0,z1,count in [('mouth_corner',-5,-1,-4,0,16),
                                  ('fair_region',-6,-1,-5,0,25),
                                  ('eyelid_support',1,5,4,5,4)]:
        faces = [int(f) for f,q in mesh['faces'].items()
                 if all(cell(mesh['vertices'][str(v)]) is not None and
                        x0 <= cell(mesh['vertices'][str(v)])[0] <= x1 and
                        z0 <= cell(mesh['vertices'][str(v)])[1] <= z1 for v in q['vertices'])]
        assert len(faces) == count,(name,len(faces))
        local.named(s,name,faces,'face')
    local.named(s,'fair_landmark',[front[(-5,-2)]],'vertex')
    return front


def degrees(mesh):
    result = {int(v):0 for v in mesh['vertices']}
    for edge in mesh['edges'].values():
        for v in edge['vertices']:
            result[v] += 1
    return result


def candidate_rotation(mesh, endpoints, required=None):
    owners = [int(f) for f,q in mesh['faces'].items()
              if any(set(pair)==set(endpoints) for pair in zip(q['vertices'],q['vertices'][1:]+q['vertices'][:1]))]
    if len(owners) != 2:
        return []
    degree = degrees(mesh)
    if sorted(degree[v] for v in endpoints) != [4,5]:
        return []
    ring = previous.boundary(mesh,owners)
    ring = ring[ring.index(endpoints[0]):]+ring[:ring.index(endpoints[0])]
    assert len(ring)==6 and ring[3]==endpoints[1]
    result = []
    for rotation in (1,2):
        new = [ring[rotation],ring[rotation+3]]
        if sorted(degree[v] for v in new) != [3,4]:
            continue
        old_pair = (next(v for v in endpoints if degree[v]==5),next(v for v in new if degree[v]==3))
        if required is None or old_pair==required:
            result.append((rotation,owners,ring,old_pair,
                           (next(v for v in new if degree[v]==4),next(v for v in endpoints if degree[v]==4))))
    return result


def virtual_rotate(mesh, candidate):
    rotation,owners,ring,_,_ = candidate
    mesh = copy.deepcopy(mesh)
    ring = ring[rotation:]+ring[:rotation]
    for owner,quad in zip(owners,[ring[:4],[ring[3],ring[4],ring[5],ring[0]]]):
        mesh['faces'][str(owner)]['vertices'] = quad
    pairs = {tuple(sorted(pair)) for q in mesh['faces'].values()
             for pair in zip(q['vertices'],q['vertices'][1:]+q['vertices'][:1])}
    mesh['edges'] = {str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))}
    return mesh


def oriented_ring(vertices):
    return min(tuple(vertices[i:]+vertices[:i]) for i in range(len(vertices)))


def preserved_fields(before, after, affected):
    affected = set(map(str, affected))
    assert all(after['faces'][f] == face for f, face in before['faces'].items() if f not in affected)
    # Topology edits may retire interior edges; every surviving geometric edge
    # must retain its authored metadata, independently of generated numeric IDs.
    old = {tuple(sorted(e['vertices'])): e for e in before['edges'].values()}
    new = {tuple(sorted(e['vertices'])): e for e in after['edges'].values()}
    for pair in old.keys() & new.keys():
        assert old[pair] == new[pair], pair


def pole_route(s, front):
    before = s.mesh()
    shape = [(front[(-4,-4)],front[(-4,-3)]),(front[(-5,-5)],front[(-5,-4)])]
    offsets = [[-(q-p)*.15 for p,q in zip(before['vertices'][str(a)],before['vertices'][str(b)])]
               for a,b in shape]
    head.apply(s,'corner_flow',dict(kind='solved_quad_junction',params=dict(
        boundary_anchor=before['vertices'][str(front[(-5,-4)])],anchor_tolerance=1e-5,
        topology=dict(kind='horizontal_pole_quartet'),iterations=1024,tolerance=1e-5)),'mouth_corner')
    for i,((vertex,_),offset) in enumerate(zip(shape,offsets)):
        detail.masked_move(s,'corridor_shape_'+str(i),{int(v):float(int(v)==vertex) for v in s.mesh()['vertices']},offset)
    before = s.snapshot('before-pole-route')
    candidates = [(int(e),q['vertices'],c) for e,q in before['edges'].items() if shape[0][0] in q['vertices']
                  for c in candidate_rotation(before,q['vertices'])]
    assert len(candidates)==1,len(candidates)
    seed,first,candidate = candidates[0]
    middle = virtual_rotate(before,candidate)
    second = sorted([shape[1][0],front[(-5,-4)]])
    following = candidate_rotation(middle,second,candidate[-1])
    assert len(following)==1
    final = virtual_rotate(middle,following[0])
    local.named(s,'pole_seed',[seed],'edge')
    params = dict(steps=[dict(endpoints=[before['vertices'][str(v)] for v in edge],rotation=c[0])
                        for edge,c in [(first,candidate),(second,following[0])]],
                  anchor_tolerance=1e-5,max_distance=.04)
    revision = s.rev
    bad = copy.deepcopy(params);bad['steps'][1]['endpoints'][0]=[100,100,100]
    rejected = s.apply('reject_late_route',[dict(command='apply_to_selection',name='pole_seed',
        operation=dict(kind='quad_pole_route',params=bad))],ok=False)
    assert rejected['revision']==revision and s.mesh()==before
    head.apply(s,'corner_route',dict(kind='quad_pole_route',params=params),'pole_seed')
    after = s.snapshot('after-pole-route')
    assert before['vertices']==after['vertices']
    assert len(before['faces'])==len(after['faces']) and len(before['edges'])==len(after['edges'])
    assert {oriented_ring(q['vertices']) for q in final['faces'].values()}=={oriented_ring(q['vertices']) for q in after['faces'].values()}
    changed = [int(f) for f in before['faces'] if before['faces'][f]['vertices']!=after['faces'][f]['vertices']]
    preserved_fields(before,after,changed)
    poles = []
    degree = degrees(after)
    for valence in (3,5):
        pole = surface.ids(s,'corner_route.vertices.pole_'+str(valence),1,'vertex')[0]
        assert degree[pole]==valence
        poles.append(pole)
    s.evidence['pole_route'] = dict(steps=2,late_failure_atomic=True,fixed_vertices=len(before['vertices']),
        changed_faces=len(changed),**surface.audit_fields(before,after,changed),**head.closed(after,len(before['faces'])))
    # Replaced source faces retire from static selections. Rebuild the target
    # from surviving collar faces plus the junction's named replacement output.
    collar=surface.ids(s,'fair_region',9)
    patch=surface.ids(s,'corner_flow.faces',16)
    local.named(s,'fair_region',sorted(set(collar+patch)),'face')
    return poles


def support_row(s, front):
    before = s.mesh();selected=surface.ids(s,'eyelid_support',4)
    params=dict(start_anchor=before['vertices'][str(front[(2,4)])],
                end_anchor=before['vertices'][str(front[(4,5)])],anchor_tolerance=1e-5,max_distance=.04)
    head.apply(s,'eyelid_row',dict(kind='solved_quad_strip_insert',params=params),'eyelid_support')
    after=s.snapshot('long-eyelid-row')
    preserved_fields(before,after,selected)
    row=surface.ids(s,'eyelid_row.vertices.row',6,'vertex')
    assert all(after['vertices'][v]==p for v,p in before['vertices'].items())
    error=0.
    for v in row[1:-1]:
        neighbors=[next(x for x in e['vertices'] if x!=v) for e in after['edges'].values() if v in e['vertices']]
        target=[sum(after['vertices'][str(n)][k] for n in neighbors)/len(neighbors) for k in range(3)]
        error=max(error,math.dist(target,after['vertices'][str(v)]))
    assert error<2e-7
    s.evidence['long_row']=dict(source_faces=4,replacement_faces=8,interior_vertices=4,
        maximum_harmonic_residual=error,**surface.audit_fields(before,after,selected),**head.closed(after,len(before['faces'])+4))
    return row


def profile_row(s,row):
    before=s.mesh();points={int(v):p for v,p in before['vertices'].items()}
    pins={row[0],row[2],row[-1]};rails={}
    for v in row:
        if v in pins:continue
        neighbors=[next(x for x in e['vertices'] if x!=v) for e in before['edges'].values()
                   if v in e['vertices'] and not all(x in row for x in e['vertices'])]
        rails[v]=max(neighbors,key=lambda n:points[n][2])
    length=[0.]
    for a,b in zip(row,row[1:]):length.append(length[-1]+math.dist(points[a],points[b]))
    profile=[dict(at=0.,distance=.003),dict(at=.5,distance=.006),dict(at=1.,distance=.002)]
    taper=length[-1]*.35
    params=dict(start_anchor=points[row[0]],anchor_tolerance=1e-5,pin_anchors=[points[row[2]]],
                rails=[dict(vertex_anchor=points[v],toward_anchor=points[n]) for v,n in rails.items()],
                profile=profile,taper_length=taper,max_distance=.02)
    head.apply(s,'row_profile',dict(kind='profile_quad_row',params=params),'eyelid_row.edges.row')
    after=s.snapshot('profiled-eyelid-row')
    assert before['faces']==after['faces'] and before['edges']==after['edges'] and before['game_attributes']==after['game_attributes']
    error=0.;motions=[]
    for i,v in enumerate(row):
        if v in pins:
            assert points[v]==after['vertices'][str(v)];continue
        at=length[i]/length[-1];a,b=next((a,b) for a,b in zip(profile,profile[1:]) if a['at']<=at<=b['at'])
        t=(at-a['at'])/(b['at']-a['at']);distance=(a['distance']*(1-t)+b['distance']*t)*min(1.,min(abs(length[i]-length[row.index(p)]) for p in pins)/taper)
        delta=[q-p for p,q in zip(points[v],points[rails[v]])];norm=math.sqrt(sum(x*x for x in delta))
        target=[p+d*distance/norm for p,d in zip(points[v],delta)]
        error=max(error,math.dist(target,after['vertices'][str(v)]));motions.append(math.dist(points[v],after['vertices'][str(v)]))
    assert error<2e-7 and min(motions)>1e-5 and max(motions)-min(motions)>1e-4
    assert all(after['vertices'][str(v)]==p for v,p in points.items() if v not in rails)
    s.evidence['profile_row']=dict(pinned_vertices=len(pins),moved_vertices=len(motions),motions=motions,
                                 maximum_target_error=error,**head.closed(after,len(before['faces'])))


def bending(mesh,selected,scale=None):
    """Independent one-level CC graph Laplacians in world coordinates."""
    points={int(v):p for v,p in mesh['vertices'].items()}
    faces={int(f):q['vertices'] for f,q in mesh['faces'].items()}
    boundary=set(previous.boundary(mesh,selected))
    interior={v for f in selected for v in faces[f]}-boundary
    mean=lambda ps:[sum(p[k] for p in ps)/len(ps) for k in range(3)]
    face_points={f:mean([points[v] for v in vs]) for f,vs in faces.items()}
    owners={}
    for f,vs in faces.items():
        for pair in zip(vs,vs[1:]+vs[:1]):owners.setdefault(tuple(sorted(pair)),[]).append(f)
    patch_edges={tuple(sorted(pair)) for f in selected for pair in zip(faces[f],faces[f][1:]+faces[f][:1])}
    if scale is None:scale=min(math.dist(points[a],points[b]) for a,b in patch_edges)
    edge_points={pair:mean([points[v] for v in pair]+[face_points[f] for f in fs])
                 for pair,fs in owners.items() if len(fs)==2}
    vertex_points={}
    neighbors={}
    for v in interior:
        edges=[pair for pair in owners if v in pair];neighbors[v]=edges;n=len(edges)
        incident=[f for f,vs in faces.items() if v in vs]
        assert len(incident)==n
        fav=mean([face_points[f] for f in incident]);mid=mean([mean([points[x] for x in e]) for e in edges])
        vertex_points[v]=[(fav[k]+2*mid[k]+(n-3)*points[v][k])/n for k in range(3)]
    residuals=[math.dist(vertex_points[v],mean([edge_points[e] for e in neighbors[v]]))**2 for v in interior]
    for edge in patch_edges:
        if all(v in interior for v in edge):
            assert len(owners[edge])==2
            residuals.append(math.dist(edge_points[edge],mean([vertex_points[v] for v in edge]+
                              [face_points[f] for f in owners[edge]]))**2)
    assert residuals and scale>0
    return sum(residuals)/len(residuals)/scale**2,scale,len(residuals)


def fair(s):
    before=s.mesh();selected=surface.ids(s,'fair_region',25)
    pins=surface.ids(s,'fair_landmark',1,'vertex')
    boundary=set(previous.boundary(before,selected))
    interior={v for f in selected for v in before['faces'][str(f)]['vertices']}-boundary
    params=dict(strength=.9,iterations=256,tolerance=1e-5,max_displacement=.02)
    report=s.surface(dict(kind='inspect_subdivision_patch_fair',selection='fair_region',pins='fair_landmark',params=params))['result']['report']
    head.apply(s,'fairing',dict(kind='subdivision_patch_fair',pins='fair_landmark',params=params),'fair_region')
    after=s.snapshot('after-fair-cage')
    assert before['faces']==after['faces'] and before['edges']==after['edges'] and before['game_attributes']==after['game_attributes']
    free=interior-set(pins)
    assert all(p==after['vertices'][v] for v,p in before['vertices'].items() if int(v) not in free)
    b0,scale,samples=bending(before,selected);b1,_,_=bending(after,selected,scale)
    assert b1<b0 and abs(b0-report['initial_bending'])<1e-8 and abs(b1-report['bending'])<1e-8
    motion=max(math.dist(before['vertices'][str(v)],after['vertices'][str(v)]) for v in free)
    assert 1e-6<motion<=params['max_displacement']
    assert report['converged'] and report['projected_residual']<=params['tolerance']
    s.evidence['fairing']=dict(report=report,independent_bending_before=b0,independent_bending_after=b1,
        samples=samples,fixed_boundary_vertices=len(boundary),explicit_pins=len(pins),max_motion=motion,
        **head.closed(after,len(before['faces'])))
    return selected,scale


def pose_controls(s,cage,poles):
    blink_rim=surface.ids(s,'right_eye_bands.vertices.loop_2',8,'vertex')
    center,height,upper,lower=detail.rim_groups(cage,blink_rim)
    width=max(abs(cage['vertices'][str(v)][0]-center[0]) for v in blink_rim)
    blink={}
    for v,p in cage['vertices'].items():
        lateral=max(0.,1.-max(0.,abs(p[0]-center[0])-width)/(width*.9))
        depth=max(0.,1.-abs(p[1]-center[1])/.15)
        vertical=max(0.,min(1.,(p[2]-center[2])/height))*max(0.,1.-max(0.,p[2]-center[2]-height)/(height*1.5))
        blink[int(v)]=round(8*lateral*depth*vertical)/8
    rim=surface.ids(s,'lip_bands.vertices.loop_2',8,'vertex')
    center,height,_,_=detail.rim_groups(cage,rim)
    width=max(abs(cage['vertices'][str(v)][0]-center[0]) for v in rim)
    corners=[v for v in rim if abs(cage['vertices'][str(v)][0]-center[0])>width*.8]
    pole_center=[sum(cage['vertices'][str(v)][k] for v in poles)/len(poles) for k in range(3)]
    smile={}
    for v,p in cage['vertices'].items():
        lateral=max(0.,1.-abs(abs(p[0]-center[0])-width)/(width*3.))
        vertical=max(0.,1.-abs(p[2]-center[2])/(height*2.5))
        depth=max(0.,1.-abs(p[1]-center[1])/.2)
        cheek=.5*max(0.,1.-math.dist(p,pole_center)/.25)
        smile[int(v)]=round(8*max(lateral*vertical*depth,cheek))/8
    return dict(blink=blink,smile=smile,upper=upper,lower=lower,corners=corners)


def pose_set(s,checkpoint,stage,cage,controls,row,poles,selected,scale):
    measurements={}
    for pose in ('neutral','blink','smile'):
        s.call(dict(command='load',expected_revision=s.rev,path=str(checkpoint)))
        assert s.mesh()==cage
        if pose!='neutral':
            offset=[0,0,(-1 if pose=='blink' else 1)/64]
            report=detail.masked_move(s,stage+'_'+pose,controls[pose],offset)
            after=s.mesh()
            if pose=='blink':
                motions=[math.dist(cage['vertices'][str(v)],after['vertices'][str(v)]) for v in row[1:-1]]
                assert sum(x>1e-5 for x in motions)>=2
                oldgap=detail.gap(cage,controls['upper'],controls['lower']);newgap=detail.gap(after,controls['upper'],controls['lower'])
                assert newgap<oldgap-.005
                report.update(inserted_vertex_motion=motions,opening_before=oldgap,opening_after=newgap)
            else:
                motions=[math.dist(cage['vertices'][str(v)],after['vertices'][str(v)]) for v in poles]
                assert min(motions)>1e-5
                lift=sum(after['vertices'][str(v)][2]-cage['vertices'][str(v)][2] for v in controls['corners'])/len(controls['corners'])
                assert lift>.004
                report.update(relocated_pole_motion=motions,mean_corner_lift=lift)
            s.evidence[stage+'_'+pose]=report
        label=stage+'-'+pose
        posed=s.snapshot(label+'-cage');s.export(label+'-cage')
        measurements[pose]=bending(posed,selected,scale)[0]
        detail.smooth_export(s,label+'-smooth')
    return measurements


def run(binary,output,reference):
    s=Session(binary,output,reference)
    try:
        for op in ('solved_quad_strip_insert','profile_quad_row','quad_pole_route','subdivision_patch_fair'):
            s.call(dict(command='describe_operation',operation=op))
        base(s)
        front=configure_base(s)
        poles=pole_route(s,front)
        row=support_row(s,front)
        profile_row(s,row)
        local.lip_fit(s)
        before=s.snapshot('before-fair-cage')
        controls=pose_controls(s,before,poles)
        before_path=s.checkpoint('before-fair-cage')
        selected,scale=fair(s)
        after=s.mesh();after_path=s.checkpoint('after-fair-cage')
        comparison={stage:pose_set(s,path,stage,cage,controls,row,poles,selected,scale)
                    for stage,path,cage in [('before',before_path,before),('after',after_path,after)]}
        for pose in ('neutral','blink','smile'):
            assert comparison['after'][pose]<comparison['before'][pose],comparison
        s.evidence['pose_bending_comparison']=comparison
    finally:
        s.finish()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    args=parser.parse_args();output=args.out.resolve();binary=args.binary.resolve()
    output.mkdir(parents=True,exist_ok=False)
    digest=hashlib.sha256(binary.read_bytes()).hexdigest()
    modes=('reference','gpu') if args.mode=='both' else (args.mode,)
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        tasks=[pool.submit(run,binary,output/mode,mode=='reference') for mode in modes]
        for task in tasks:task.result()
    comparison=None
    if args.mode=='both':
        counts={}
        for pattern in ('*-mesh.json','*.glb'):
            files=list((output/'reference').glob(pattern))
            assert {p.name for p in files}=={p.name for p in (output/'gpu').glob(pattern)}
            for p in files:assert p.read_bytes()==(output/'gpu'/p.name).read_bytes(),p.name
            counts[pattern]=len(files)
        comparison=dict(exact_mesh_pairs=counts['*-mesh.json'],byte_identical_glb_pairs=counts['*.glb'])
    assert hashlib.sha256(binary.read_bytes()).hexdigest()==digest
    driver.save(output/'summary.json',dict(status='pass',binary_sha256=digest,
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),comparison=comparison,
        helper_sha256={str(Path(m.__file__).relative_to(ROOT)):hashlib.sha256(Path(m.__file__).read_bytes()).hexdigest()
                       for m in (detail,local,surface,previous,head,driver)},
        checks={mode:json.loads((output/mode/'evidence.json').read_text()) for mode in modes}))
    print(json.dumps(dict(output=str(output),comparison=comparison)))


if __name__=='__main__':
    main()
