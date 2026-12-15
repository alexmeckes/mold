"""Public direct-operation witness for asymmetric tapered half-housings, across three planes."""
import argparse
import collections
import json
import math
import struct
import sys
import tempfile
from pathlib import Path

sys.path[:0] = [str(Path.cwd()/'sdk/python'), str(Path.cwd()/'scripts')]
from mesh_kernel import Client, KernelError
from review_attribute_quality import assert_polymesh_f32_exact

POLYGON = [(-1.,-.5),(.5,-.5),(1.,0.),(.5,.75),(-.75,.75)]
LENGTH = 1.25
SCALE = .75
PLANE = .125

def source(axis, side):
    def world(distance,u,v):
        point = [0.,0.,0.]
        point[axis] = PLANE+side*distance
        point[(axis+1)%3] = u
        point[(axis+2)%3] = side*v
        return point
    stations = [world(0.,u,v) for u,v in POLYGON] + [
        world(LENGTH,SCALE*u+.0625,SCALE*v-.03125) for u,v in POLYGON]
    faces = [[i,(i+1)%5,5+(i+1)%5,5+i] for i in range(5)] + [list(range(5,10))]
    return dict(kind='indexed_surface',parameters=dict(params=dict(positions=stations,faces=faces,
                coordinate_bound=4,max_rounding_error=0,material=19)))


def edit(client, op, prefix):
    return client.apply([dict(command='operation', operation=op,output_prefix=prefix)], request_id=prefix)


def mesh(client):
    return client.call(dict(command='get_mesh'))['mesh']


def role(client, name, kind, count):
    refs = client.call(dict(command='resolve',name=name))['references']
    assert len(refs)==count and all(r['entity']['kind']==kind for r in refs),name
    return [r['entity']['id'] for r in refs]


def exact_point(p):
    return struct.pack('<fff',*p)


def audit(client,before,axis,seam):
    after = mesh(client)
    coords = {tuple(p):int(v) for v,p in after['vertices'].items()}
    assert len(coords)==len(after['vertices'])==15
    assert len(after['faces'])==12 and len(after['edges'])==25
    reflected = {}
    for v,p in before['vertices'].items():
        assert exact_point(p) == exact_point(after['vertices'][v])
        q = list(p)
        q[axis] = 2*PLANE-q[axis]
        reflected[int(v)] = coords[tuple(q)]
        assert (reflected[int(v)]==int(v))==(p[axis]==PLANE)
    for edge in seam:
        assert before['edges'][str(edge)]==after['edges'][str(edge)]
    for fid, face in before['faces'].items():
        assert face==after['faces'][fid]
        ring = [reflected[v] for v in face['vertices']]
        match, = [f for i,f in after['faces'].items() if i not in before['faces'] and set(f['vertices'])==set(ring)]
        # Compare winding cyclically, preserving each corner's UV association.
        got=match['vertices']
        i=got.index(ring[0])
        assert [got[(i-j)%len(got)] for j in range(len(got))]==ring
        assert [match['corner_uvs'][(i-j)%len(got)] for j in range(len(got))]==face['corner_uvs']
        assert match['material']==face['material']==19
    incidence = collections.Counter()
    for f in after['faces'].values():
        ring=f['vertices']
        incidence.update(zip(ring,ring[1:]+ring[:1]))
    assert all(n==1 and incidence[(b,a)]==1 for (a,b),n in incidence.items())
    area = .5*sum(u*w-v*t for (u,v),(t,w) in zip(POLYGON,POLYGON[1:]+POLYGON[:1]))
    volume = 2*LENGTH*area*(1+SCALE+SCALE*SCALE)/3
    state = client.inspect()['mesh']
    assert state['boundary_edges']==0 and state['components']==1 and state['euler_characteristic']==2
    assert abs(state['signed_volume']-volume)<1e-10, (volume,state['signed_volume'])
    return after,dict(vertices=15,edges=25,faces=12,shared_seam_edges=len(seam),paired_face_rings=6,
                      expected_volume=volume,observed_volume=state['signed_volume'])


def run(args):
    rows={}
    cpu={}
    for reference in (True,False):
        for axis in range(3):
            for side in (1,-1):
                with Client(args.candidate,reference=reference) as client:
                    caps=client.call(dict(command='capabilities'))
                    backend=caps['backend']
                    edit(client,source(axis,side),'half')
                    before=mesh(client)
                    faces=role(client,'half.faces','face',6)
                    seam=role(client,'half.edges.boundary','edge',5)
                    params=dict(axis='xyz'[axis],offset=PLANE,side='positive' if side>0 else 'negative')
                    def op(params):
                        return dict(kind='mirror_weld',parameters=dict(faces=faces,seam=seam,params=params))
                    saved=client.inspect()
                    try:
                        edit(client,op(dict(params,offset=math.nextafter(PLANE,math.inf))),'misaligned')
                    except KernelError:
                        assert client.inspect()==saved
                    else:
                        raise AssertionError('accepted a seam one authored f64 ULP away')
                    edit(client,op(params),'weld')
                    after,row=audit(client,before,axis,seam)
                    key=(axis,side)
                    if reference: cpu[key]=after
                    else: assert_polymesh_f32_exact(cpu[key],after)
                    with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
                        checkpoint=Path(work)/'weld.json'
                        client.call(dict(command='save',path=str(checkpoint)))
                        with Client(args.candidate,reference=reference) as reopened:
                            reopened.call(dict(command='load',expected_revision=0,path=str(checkpoint)))
                            assert_polymesh_f32_exact(after,mesh(reopened))
                    rows[f'{backend}/{params["axis"]}/{params["side"]}']=row
    args.out.write_text(json.dumps(rows,indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--candidate',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    run(p.parse_args())
