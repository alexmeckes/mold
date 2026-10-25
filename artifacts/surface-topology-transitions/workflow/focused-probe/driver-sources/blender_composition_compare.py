#!/usr/bin/env python3
"""Bounded cut→bevel→directional shell→bend→subdivide native comparison.

No timing claims. Complete bevel endpoints are compared quantitatively before
the separate shared interior sequence discards |local y|>2. Native shell is a
region extrusion along +Z, not a claim of normal-thickness Solidify parity.
"""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import subprocess

from check import Client, ROOT, save
from blender_compare import compare, kernel_record, new_output, obj_input

STAGES = ['source', 'cut', 'bevel_trim', 'shell', 'bend', 'subdivision']


def fixture(scale=1., quarter_turn=False):
    def world(p):
        x,y,z=(v*scale for v in p)
        return [-y,x,z] if quarter_turn else [x,y,z]
    points=[world([x,y,-abs(x)]) for y in [-3,-2,0,2,3] for x in [-1,0,1]]
    faces=[]
    for j in range(4):
        for i in range(2):
            a=j*3+i
            faces.append([a,a+1,a+4,a+3])
    return dict(scale=scale, quarter_turn=quarter_turn, points=points, faces=faces,
                uv0=[[[((i%3)-1+1)/2, ([-3,-2,0,2,3][i//3]+3)/6] for i in f] for f in faces],
                cut_point=world([0,1,0]), cut_normal=[-1,0,0] if quarter_turn else [0,1,0],
                cut_path=[world(p) for p in [[-1,1,-1],[0,1,0],[1,1,-1]]])


def topology(mesh, closed):
    points=mesh['vertices']
    assert points and all(len(p)==3 and all(math.isfinite(x) for x in p) for p in points), 'nonfinite/empty coordinates'
    counts=Counter()
    signs=Counter()
    for f in mesh['faces']:
        vs=f['vertices']
        assert len(vs)==4, ('expected quads',len(vs))
        assert len(set(vs))==4
        assert all(isinstance(v,int) and 0<=v<len(points) for v in vs), 'invalid vertex index'
        for a,b in zip(vs,vs[1:]+vs[:1]):
            edge=tuple(sorted((a,b)))
            counts[edge]+=1
            signs[edge]+=1 if a<b else -1
    assert all(n in [1,2] for n in counts.values())
    assert all(signs[e]==0 for e,n in counts.items() if n==2), 'inconsistent winding'
    boundary=sum(n==1 for n in counts.values())
    assert (boundary==0) == closed
    assert set(counts)=={tuple(sorted(e['vertices'])) for e in mesh['edges']}, 'loose/missing edge'
    graph={i:set() for i in range(len(points))}
    for a,b in counts:
        graph[a].add(b);graph[b].add(a)
    seen=set();stack=[0]
    while stack:
        v=stack.pop()
        if v in seen:continue
        seen.add(v);stack.extend(graph[v]-seen)
    assert len(seen)==len(points), 'disconnected/orphan vertices'
    euler=len(mesh['vertices'])-len(counts)+len(mesh['faces'])
    assert euler==(2 if closed else 1), euler
    volume=0.
    for tri in mesh['triangles']:
        a,b,c=(mesh['vertices'][i] for i in tri)
        cross=[b[1]*c[2]-b[2]*c[1],b[2]*c[0]-b[0]*c[2],b[0]*c[1]-b[1]*c[0]]
        volume+=sum(a[k]*cross[k] for k in range(3))/6
    if closed:
        assert volume>0, ('nonpositive volume',volume)
    return dict(vertices=len(mesh['vertices']),edges=len(counts),faces=len(mesh['faces']),
                boundary_edges=boundary,euler=euler,signed_volume=volume,
                bounds=dict(min=[min(p[k] for p in mesh['vertices']) for k in range(3)],
                            max=[max(p[k] for p in mesh['vertices']) for k in range(3)]))


def independent_checks(stages,case):
    s=case['scale']
    source,cut,bevel,shell=(stages[k] for k in ['source','cut','bevel_trim','shell'])
    assert len(source['faces'])==8 and len(source['vertices'])==15
    assert len(cut['faces'])==10 and len(cut['vertices'])==18
    assert len(bevel['faces'])==12 and len(bevel['vertices'])==20
    assert len(shell['faces'])==38 and len(shell['vertices'])==40
    # Independent rectangular projected footprint and signed volume, unaffected
    # by bevel shape: the formed graph occupies XY width 2s by length 4s.
    tol=2e-5*s
    bounds=topology(bevel,False)['bounds']
    expected=[[-2*s,-s,-s],[2*s,s,0]] if case['quarter_turn'] else [[-s,-2*s,-s],[s,2*s,0]]
    # Ridge is rounded below zero; only footprint and outer minimum are fixed.
    assert max(abs(bounds['min'][k]-expected[0][k]) for k in range(3))<tol
    assert max(abs(bounds['max'][k]-expected[1][k]) for k in range(2))<tol
    # A circular 90-degree native bevel with physical offset .125s places
    # shoulder witnesses .125s/sqrt(2) from the ridge and its center at
    # -.125s*(sqrt(2)-1), independent of either implementation's topology IDs.
    across = .125*s/math.sqrt(2)
    for x,z in [(-across,-across),(0.,-.125*s*(math.sqrt(2)-1)),(across,-across)]:
        q=[0.,x,z] if case['quarter_turn'] else [x,0.,z]
        assert min(max(abs(a-b) for a,b in zip(q,v)) for v in bevel['vertices'])<tol
    shell_metrics=topology(shell,True)
    assert abs(shell_metrics['signed_volume']-8*s*s*(0.0625*s))<2e-5*s**3
    # Match paired directional samples by projected coordinates and source depth.
    for p in bevel['vertices']:
        for factor in [-.5,.5]:
            q=[p[0],p[1],p[2]+factor*.0625*s]
            assert min(max(abs(a-b) for a,b in zip(q,v)) for v in shell['vertices'])<tol
    assert len(stages['subdivision']['faces'])==4*len(stages['bend']['faces'])
    return {stage:topology(stages[stage],stage in ['shell','bend','subdivision']) for stage in STAGES}


def kernel(binary,out,case,reference):
    out.mkdir()
    client=Client(binary,out,reference)
    revision=0
    serial=0
    snapshots={}
    try:
        capabilities=client.call(dict(command='capabilities'))
        assert (capabilities['backend']=='explicit-reference')==reference
        if not reference:
            assert capabilities['adapter']
        path=out/'source.obj';obj_input(case,path)
        revision=client.call(dict(command='import_obj',path=str(path),expected_revision=0))['revision']
        def apply(commands):
            nonlocal serial,revision
            serial+=1
            result=client.call(dict(command='apply',request_id=f'stage-{serial}',expected_revision=revision,commands=commands))
            revision=result['current_revision']
        def mesh():
            return client.call(dict(command='get_mesh'))['mesh']
        def current_selection(name,kind,ids):
            return dict(command='set_selection',name=name,selection=dict(entities=[dict(kind=kind,id=i) for i in ids]))
        def edit(name,kind,ids,operation,prefix):
            assert ids and len(set(ids))==len(ids)
            apply([current_selection(name,kind,ids),dict(command='apply_to_selection',name=name,operation=operation,output_prefix=prefix)])
        def face_ids(value):
            return [int(i) for i in value['faces']]
        source=mesh();assert len(source['faces'])==8
        apply([dict(command='operation',operation=dict(kind='game',parameters=dict(kind='edit',faces=face_ids(source),edit=dict(kind='set_colors',rgba=[.25,.5,.75,1]))))])
        def snapshot(stage):
            value=mesh();save(out/(stage+'.mesh.json'),value)
            snapshots[stage]=kernel_record(value)
            return value
        source=snapshot('source')
        edit('cut-source','face',face_ids(source),dict(kind='knife_path',points=case['cut_path']),'cut')
        cut=snapshot('cut');assert len(cut['faces'])==10
        s=case['scale']
        def local(p):
            return [p[1],-p[0],p[2]] if case['quarter_turn'] else p
        ridge=[int(i) for i,e in cut['edges'].items() if all(abs(local(cut['vertices'][str(v)])[0])<s*1e-6 and abs(cut['vertices'][str(v)][2])<s*1e-6 for v in e['vertices'])]
        assert len(ridge)==5
        profile=[[1,0],[1-math.sqrt(.5),1-math.sqrt(.5)],[0,1]]
        edit('ridge','edge',ridge,dict(kind='bevel_quad_chain_controlled',params=dict(width=dict(kind='constant',width=.125*s),profile=profile,ends=dict(kind='quad_transition',start_length=s,end_length=s))),'bevel')
        full=snapshot('bevel_full');assert len(full['faces'])==18 and len(full['vertices'])==26
        outside=[int(i) for i,f in full['faces'].items() if any(abs(local(full['vertices'][str(v)])[1])>2*s+s*1e-6 for v in f['vertices'])]
        assert len(outside)==6, ('unexpected endfan selection',len(outside))
        edit('excluded-endbands','face',outside,dict(kind='delete_faces'),'trim')
        detailed=snapshot('bevel_trim');assert len(detailed['faces'])==12
        edit('detailed-sheet','face',face_ids(detailed),dict(kind='directional_quad_shell',params=dict(thickness=.0625*s,placement='centered',direction=[0,0,1])),'shell')
        solid=snapshot('shell')
        vertices=[int(i) for i in solid['vertices']];assert len(vertices)==40
        edit('solid-vertices','vertex',vertices,dict(kind='deform',deformation=dict(kind='bend',origin=[0,0,-.5*s],length=2*s,angle_degrees=20)),'bend')
        bent=snapshot('bend')
        edit('bent-body','face',face_ids(bent),dict(kind='subdivide'),'subdivision')
        snapshot('subdivision')
        assert client.call(dict(command='intersections'))['intersections']==[]
        return dict(backend=capabilities['backend'],adapter=capabilities['adapter'],stages=snapshots)
    finally:
        client.close()


def endpoint_difference(native, kernel):
    """Finite represented-surface samples, including all endpoints; no parity gate.

    This is a bidirectional sampled distance, not a continuous Hausdorff bound.
    Vertices, triangle edge midpoints and centroids probe each triangulated surface.
    """
    def sub(a,b): return [x-y for x,y in zip(a,b)]
    def dot(a,b): return sum(x*y for x,y in zip(a,b))
    def segment_distance(p,a,b):
        ab=sub(b,a); length=dot(ab,ab)
        t=max(0.,min(1.,dot(sub(p,a),ab)/length)) if length else 0.
        return sum((p[i]-a[i]-t*ab[i])**2 for i in range(3))
    def triangle_distance(p,a,b,c):
        ab,ac,ap=sub(b,a),sub(c,a),sub(p,a)
        aa,bb,cc=dot(ab,ab),dot(ab,ac),dot(ac,ac)
        det=aa*cc-bb*bb
        if det>0.:
            u=(dot(ap,ab)*cc-dot(ap,ac)*bb)/det
            v=(dot(ap,ac)*aa-dot(ap,ab)*bb)/det
            if u>=0. and v>=0. and u+v<=1.:
                return sum((ap[i]-u*ab[i]-v*ac[i])**2 for i in range(3))
        return min(segment_distance(p,a,b),segment_distance(p,b,c),segment_distance(p,c,a))
    def directed(source,target):
        triangles=[[target['vertices'][i] for i in t] for t in target['triangles']]
        samples=list(source['vertices'])
        for triangle in source['triangles']:
            a,b,c=[source['vertices'][i] for i in triangle]
            samples.extend([[sum(v[i] for v in (a,b,c))/3 for i in range(3)]])
            samples.extend([[(x+y)/2 for x,y in zip(u,v)] for u,v in ((a,b),(b,c),(c,a))])
        distances=[math.sqrt(max(0.,min(triangle_distance(p,*t) for t in triangles))) for p in samples]
        return dict(samples=len(samples),maximum=max(distances),rms=math.sqrt(sum(d*d for d in distances)/len(distances)))
    def counts(mesh):
        return dict(vertices=len(mesh['vertices']),edges=len(mesh['edges']),faces=len(mesh['faces']),
                    triangles=len(mesh['triangles']),polygon_degrees=dict(Counter(str(len(f['vertices'])) for f in mesh['faces'])))
    return dict(native=counts(native),kernel=counts(kernel),
                native_to_kernel=directed(native,kernel),kernel_to_native=directed(kernel,native),
                scope='complete untrimmed bevel including both endpoints',
                distance_semantics='vertices, triangle edge midpoints and centroids to represented target triangles; not continuous Hausdorff',
                equivalent=False,reason='distinct supported endpoint constructions; no forced topology or surface equivalence')


def field_policy(stage, result):
    """Pin the observed bounded native policies; do not hide arbitrary field loss."""
    expected_uv = dict(source=0, cut=0, bevel_trim=6, shell=26, bend=26, subdivision=144)
    expected_seams = dict(source=0, cut=0, bevel_trim=17, shell=68, bend=68, subdivision=136)
    fields = result['corner_field_mismatch_faces']
    assert fields['uv0'] == expected_uv[stage], (stage, fields)
    assert all(fields[c] == 0 for c in ['uv1', 'colors', 'material', 'smooth']), (stage, fields)
    assert not result['crease_changes'], (stage, 'unexpected crease difference')
    assert len(result['seam_changes']) == expected_seams[stage], (stage, result['seam_changes'])
    assert result['edge_policy_mismatch_count'] == expected_seams[stage]
    assert all(e['native'] is False and e['kernel'] is True for e in result['seam_changes']), 'unexpected seam policy direction'


def raw_mesh_equality(reference, gpu):
    """Include topology IDs, next_id and every metadata field in backend parity."""
    expected={stage+'.mesh.json' for stage in STAGES+['bevel_full']}
    assert {p.name for p in reference.glob('*.mesh.json')}==expected
    assert {p.name for p in gpu.glob('*.mesh.json')}==expected
    for name in sorted(expected):
        assert json.loads((reference/name).read_text())==json.loads((gpu/name).read_text()), ('raw PolyMesh mismatch',name)
    return len(expected)


def run(binary,blender,out,scales=(.5,1.,2.),orientations=(False,True)):
    inputs=[binary,ROOT/'scripts/blender_composition_compare.py',ROOT/'scripts/blender_composition_worker.py']
    hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    summary=dict(intent='cut -> bevel -> directional shell -> bend -> subdivide',
                 scope='complete bevel endpoint differences plus separate shared interior composition',
                 excluded='normal-offset Solidify semantics, continuous Hausdorff guarantees, performance',
                 end_policy=dict(native_full=dict(faces=20,vertices=30,excluded_faces=8),kernel_full=dict(faces=18,vertices=26,excluded_faces=6),compared_interior=dict(faces=12,vertices=20)),
                 geometric_claim='cage positions and oriented quad incidence; differing derived triangle diagonals are counted and do not imply identical continuous surfaces',cases=[])
    for scale in scales:
        for quarter in orientations:
            name=f'scale-{scale:g}-rotation-{90 if quarter else 0}'
            folder=out/name;folder.mkdir()
            case=fixture(scale,quarter);source=folder/'fixture.json';save(source,case)
            native_out=folder/'native'
            with (folder/'blender.log').open('w') as log:
                command=[str(blender),'--background','--factory-startup','--python',str(ROOT/'scripts/blender_composition_worker.py'),'--',str(source),str(native_out)]
                subprocess.run(command,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,check=True)
            native={stage:json.loads((native_out/(stage+'.json')).read_text()) for stage in STAGES}
            native_metrics=independent_checks(native,case)
            reference=kernel(binary,folder/'reference',case,True)
            actual=kernel(binary,folder/'gpu',case,False)
            raw_pairs=raw_mesh_equality(folder/'reference',folder/'gpu')
            assert reference['stages']==actual['stages'],'CPU/actual GPU stage mismatch'
            metrics=independent_checks(reference['stages'],case)
            endpoint=endpoint_difference(json.loads((native_out/'bevel_full.json').read_text()),reference['stages']['bevel_full'])
            comparisons={stage:compare(native[stage],reference['stages'][stage]) for stage in STAGES}
            for stage,result in comparisons.items():
                assert result['geometry_and_oriented_polygon_topology_match']
                field_policy(stage,result)
            result=dict(name=name,scale=scale,rotation_degrees=90 if quarter else 0,
                        blender=json.loads((native_out/'summary.json').read_text()),
                        backend=actual['backend'],adapter=actual['adapter'],native_command=command,
                        cpu_gpu_all_stage_records_exact=True,cpu_gpu_raw_polymesh_pairs=raw_pairs,metrics=metrics,native_metrics=native_metrics,
                        complete_endpoint_comparison=endpoint,comparisons=comparisons,
                        field_policy='UV0 and seam differences pinned by stage; constant RGBA, material0, flat shading and zero creases must match. UV1 absent in both. Derived diagonals counted separately.')
            save(folder/'comparison.json',result);summary['cases'].append(result)
            save(out/'summary.json',summary)
    assert hashes=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}, 'Inputs changed during comparison'
    summary['input_sha256']=hashes
    summary['binary_sha256']=hashes[str(binary)]
    summary['performance_claim']=False
    save(out/'summary.json',summary)
    return summary


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--blender',type=Path,default=Path('/Applications/Blender.app/Contents/MacOS/Blender'))
    parser.add_argument('--single',action='store_true',help='one unit-scale, unrotated development case')
    args=parser.parse_args()
    out=new_output(args.out)
    run(args.binary.resolve(),args.blender.resolve(),out,**(dict(scales=(1.,),orientations=(False,)) if args.single else {}))
    print(out)

if __name__=='__main__':
    main()
