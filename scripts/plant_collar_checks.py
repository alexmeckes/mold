"""Independent straight octagonal collar oracle for the composable-plant fixture."""
import math
from verify_planar_offset_modeling import audit

POSITION_TOLERANCE=2e-4
AREA_TOLERANCE=2e-4
VOLUME_TOLERANCE=2e-4

def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def minus(a,b):return [x-y for x,y in zip(a,b)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def tetra(a,b,c):return dot(a,cross(b,c))/6


def check_collar(mesh,radius,lower=.25,upper=.5):
    """Check this fixed straight two-span n=8 bridge in authored coordinates.

    This is a geometric cylinder oracle, not a second implementation of the
    cubic bridge planner. The approved controls have their middle ring exactly
    halfway between lower and upper; arbitrary curved bridges are out of scope.
    """
    topology=audit(mesh)
    assert topology['components']==1 and topology['boundary_edges']==0 and topology['boundary_loops']==0 and topology['euler_characteristic']==2, ('joined collar closed sphere topology',topology)
    vertices={str(k):p for k,p in mesh['vertices'].items()};n=8;mid=(lower+upper)/2
    groups={'below':[],'above':[],'bridge':[]}
    for f in mesh['faces'].values():
        zz=[vertices[str(k)][2] for k in f['vertices']]
        role='below' if max(zz)<=lower else 'above' if min(zz)>=upper else 'bridge'
        groups[role].append(f)
    assert groups['below'] and groups['above'] and len(groups['bridge'])==16, ('collar face partition', {k:len(v) for k,v in groups.items()})
    rings=[];worst=0.
    bridge_ids={str(k) for f in groups['bridge'] for k in f['vertices']}
    assert len(bridge_ids)==24, ('collar must reuse two existing 8-vertex boundaries and one middle ring',len(bridge_ids))
    for z in [lower,mid,upper]:
        ring=[]
        for i in range(n):
            angle=math.tau*i/n;expected=[radius*math.cos(angle),radius*math.sin(angle),z]
            error,key=min((max(abs(a-b) for a,b in zip(expected,vertices[k])),k) for k in bridge_ids)
            assert error<=POSITION_TOLERANCE, ('collar cylinder sample',expected,error)
            worst=max(worst,error);ring.append(key)
        assert len(set(ring))==n, 'collar distinct ring IDs';rings.append(ring)
    assert set().union(*map(set,rings))==bridge_ids, 'collar unexpected vertices'
    shared=[]
    for ring,role in [(rings[0],'below'),(rings[-1],'above')]:
        source_pairs=[];bridge_pairs=[]
        for f in groups[role]:
            ids=list(map(str,f['vertices']));source_pairs.extend((a,b) for a,b in zip(ids,ids[1:]+ids[:1]))
        for f in groups['bridge']:
            ids=list(map(str,f['vertices']));bridge_pairs.extend((a,b) for a,b in zip(ids,ids[1:]+ids[:1]))
        for a,b in zip(ring,ring[1:]+ring[:1]):
            owners=[p for p in source_pairs if set(p)=={a,b}];bridges=[p for p in bridge_pairs if set(p)=={a,b}]
            assert len(owners)==len(bridges)==1 and owners[0]==bridges[0][::-1], ('collar boundary not genuinely shared',a,b,owners,bridges)
            shared.append([a,b])
    area=volume=0.
    for f in groups['bridge']:
        pp=[vertices[str(k)] for k in f['vertices']]
        assert len(pp)==4, 'collar bridge quads'
        for b,c in zip(pp[1:-1],pp[2:]):
            normal=cross(minus(b,pp[0]),minus(c,pp[0]));centroid=[(pp[0][k]+b[k]+c[k])/3 for k in range(3)]
            assert dot(normal,[centroid[0],centroid[1],0.])>0, 'collar exterior winding'
            area+=math.sqrt(dot(normal,normal))/2;volume+=tetra(pp[0],b,c)
    # Independently close the selected side band with its actual planar rings.
    for ring,z,sign in [(rings[0],lower,-1),(rings[-1],upper,1)]:
        for a,b in zip(ring,ring[1:]+ring[:1]):volume+=sign*tetra([0.,0.,z],vertices[a],vertices[b])
    expected_area=2*n*radius*math.sin(math.pi/n)*(upper-lower)
    expected_volume=n/2*radius**2*math.sin(math.tau/n)*(upper-lower)
    assert abs(area-expected_area)<=AREA_TOLERANCE, ('collar lateral area',area,expected_area)
    assert abs(volume-expected_volume)<=VOLUME_TOLERANCE, ('collar volume',volume,expected_volume)
    return dict(topology=topology,bridge_faces=16,shared_boundary_edges=len(shared),
                shared_boundary_ids=shared,middle_ring_ids=rings[1],maximum_position_error=worst,
                area=area,expected_area=expected_area,volume=volume,expected_volume=expected_volume,
                position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE)
