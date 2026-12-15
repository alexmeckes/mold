"""Independent skewed two-bore housing. All source coordinates are exact binary fractions."""
import collections
import json
import struct

XS = [-2., -1.75, -.75, .25, 1.75, 2.]
YS = [-1.5, -.75, 1., 1.5]
OPEN_CELLS = [(1, 1), (3, 1)]
HEIGHT = .75
DETERMINANT = 31/32

def world(x, y, z):
    return [x + y/4, y + x/8, z + x/2 - y/4]

def housing(warp=False):
    positions = [world(x, y, 0) for y in YS for x in XS]
    idx = lambda x, y: len(XS)*y+x
    top = {}
    cap_grid = []
    for j in range(len(YS)-1):
        for i in range(len(XS)-1):
            if (i,j) not in OPEN_CELLS:
                cap_grid.append([idx(i,j+1),idx(i+1,j+1),idx(i+1,j),idx(i,j)])
    width,height = len(XS)-1,len(YS)-1
    outer = ([idx(i,0) for i in range(width+1)] + [idx(width,j) for j in range(1,height+1)]
           + [idx(i,height) for i in range(width-1,-1,-1)] + [idx(0,j) for j in range(height-1,0,-1)])
    holes = [[idx(i,j),idx(i,j+1),idx(i+1,j+1),idx(i+1,j)] for i,j in OPEN_CELLS]
    loops = [outer]+holes
    faces = list(cap_grid)
    for ring in loops:
        for v in ring:
            top[v] = len(positions)
            positions.append(world(XS[v%len(XS)],YS[v//len(XS)], HEIGHT))
        for a,b in zip(ring,ring[1:]+ring[:1]):
            faces.append([a,b,top[b],top[a]])
    if warp:
        # One represented f32 ULP at a positive inner-rim height. Vertical wall quads stay planar.
        p = positions[top[holes[1][0]]]
        assert p[2]>0
        bits,=struct.unpack('<I',struct.pack('<f',p[2]))
        p[2],=struct.unpack('<f',struct.pack('<I',bits+1))
    expected_bores=sum((XS[i+1]-XS[i])*(YS[j+1]-YS[j]) for i,j in OPEN_CELLS)
    volume=HEIGHT*DETERMINANT*((XS[-1]-XS[0])*(YS[-1]-YS[0])-expected_bores)
    source=dict(kind='indexed_surface',parameters=dict(params=dict(positions=positions,faces=faces,
                  coordinate_bound=8,max_rounding_error=0,material=13)))
    return source, [[positions[top[v]] for v in ring] for ring in loops],volume

def rim_edges(published, rings):
    vertices={tuple(v):int(k) for k,v in published['vertices'].items()}
    edges={tuple(sorted(e['vertices'])):int(k) for k,e in published['edges'].items()}
    return [[edges[tuple(sorted([vertices[tuple(a)],vertices[tuple(b)]]))] for a,b in zip(r,r[1:]+r[:1])] for r in rings]

def physical_audit(client, original, completed, rings, volume, names):
    assert len(original['vertices'])==48 and len(original['edges'])==86 and len(original['faces'])==37
    assert original['vertices']==completed['vertices'] and original['edges']==completed['edges']
    assert all(completed['faces'][k]==v for k,v in original['faces'].items())
    new_id, = completed['faces'].keys()-original['faces'].keys()
    face=completed['faces'][new_id]
    assert face['hole_names']==names and face['hole_starts']==[16,20]
    cuts=[0]+face['hole_starts']+[len(face['vertices'])]
    vertices=completed['vertices']
    expected=[set(map(tuple,r)) for r in rings]
    for i in range(3):
        actual={tuple(vertices[str(v)]) for v in face['vertices'][cuts[i]:cuts[i+1]]}
        assert actual==expected[i],(i,actual,expected[i])
    stats=client.inspect()['mesh']
    assert stats['boundary_edges']==0 and stats['components']==1 and stats['euler_characteristic']==-2
    assert abs(volume-stats['signed_volume'])<1e-12
    def ray(x,y):
        return client.call(dict(command='ray_cast',origin=world(x,y,HEIGHT+4),direction=[0,0,-1]))['hit']
    for i,j in OPEN_CELLS:
        assert ray((XS[i]+XS[i+1])/2,(YS[j]+YS[j+1])/2) is None
    hit=ray(-.25,0)
    assert hit is not None and abs(hit['distance']-4)<1e-12
    return dict(components=1,observed_volume=stats['signed_volume'],analytic_volume=volume,
                through_bores=2,bridge_ray_height=hit['point'][2],face_corners=[16,4,4],
                original_vertices_unchanged=48,original_edges_unchanged=86,original_faces_unchanged=37,
                euler_characteristic=-2)

def main():
    import argparse
    import copy
    from pathlib import Path
    import sys
    import tempfile
    sys.path[:0]=[str(Path.cwd()/'sdk/python'),str(Path.cwd()/'scripts')]
    from mesh_kernel import Client, KernelError
    from review_attribute_quality import assert_polymesh_f32_exact
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--candidate',type=Path,required=True)
    ap.add_argument('--out',type=Path,required=True)
    ap.add_argument('--source-only',action='store_true')
    args=ap.parse_args()
    reports={}
    cpu=None
    for reference in [True,False]:
        with tempfile.TemporaryDirectory(dir=args.out.parent) as directory:
            for warp in [True,False]:
                with Client(args.candidate,reference=reference) as c:
                    executor=c.call(dict(command='capabilities'))['backend']
                    def apply(op,request):
                        return c.apply([dict(command='operation',operation=op,output_prefix=request)],request_id=request)
                    def get():
                        return c.call(dict(command='get_mesh'))['mesh']
                    op,points,volume=housing(warp)
                    apply(op,'housing')
                    original=get()
                    loops=rim_edges(original,points)
                    assert list(map(len,loops))==[16,4,4]
                    names=['service','coolant']
                    if args.source_only:
                        reports[f'{executor}/warp={warp}']=dict(outer=16,holes=[4,4],faces=37)
                        continue
                    def cap(outer,holes):
                        return dict(kind='cap_boundary_region',parameters=dict(outer=outer,holes=holes,params=dict(material=71)))
                    labeled=[dict(name=name,edges=edges[::-1]) for name,edges in zip(names,loops[1:])]
                    bad_holes=[dict(labeled[0]),dict(labeled[1],name=names[0])]
                    for bad,request in [(cap(loops[0],bad_holes),'duplicate-labels'),(cap(loops[0][1:],labeled),'open-rim')]:
                        rev=c.revision
                        try: apply(bad,request)
                        except KernelError: pass
                        else: raise AssertionError(request)
                        assert c.revision==rev
                        assert_polymesh_f32_exact(original,get())
                    op=cap(loops[0][::-1],labeled)
                    if warp:
                        rev=c.revision
                        try: apply(op,'warped')
                        except KernelError: pass
                        else: raise AssertionError('accepted one-f32-ULP off-plane rim')
                        assert c.revision==rev
                        assert_polymesh_f32_exact(original,get())
                        continue
                    apply(op,'close')
                    result=get()
                    row=physical_audit(c,original,result,points,volume,names)
                    new_id,=result['faces'].keys()-original['faces'].keys()
                    assert result['faces'][new_id]['material']==71
                    source_fields=copy.deepcopy(result)
                    del source_fields['faces'][new_id]
                    source_fields['next_id']=original['next_id']
                    assert_polymesh_f32_exact(original,source_fields)
                    path=Path(directory)/'housing.json'
                    c.call(dict(command='save',path=str(path)))
                    with Client(args.candidate,reference=reference) as reopened:
                        reopened.call(dict(command='load',expected_revision=0,path=str(path)))
                        assert_polymesh_f32_exact(result,reopened.call(dict(command='get_mesh'))['mesh'])
                    if reference: cpu=result
                    else: assert_polymesh_f32_exact(cpu,result)
                    reports[executor]=dict(**row,one_ulp_warp_rejected=True,native_reopen_exact=True)
    args.out.write_text(json.dumps(reports,indent=2)+'\n')

if __name__=='__main__':
    main()
