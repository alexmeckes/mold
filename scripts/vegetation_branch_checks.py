"""Independent finite-control and topology checks for an authored planar Y solid."""
import math
from verify_planar_offset_modeling import audit, loops

POSITION=2e-4


def sub(a,b):return [a[i]-b[i] for i in range(3)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def length(a):return math.sqrt(dot(a,a))
def unit(v):
    size=length(v);assert math.isfinite(size) and size>0,'zero branch tangent'
    return [x/size for x in v]

def tangent(params,arm,index):
    stations=arm['stations']
    if index==0:
        return unit([stations[0]['center'][0]-params['junction'][0],0,stations[0]['center'][1]-params['junction'][2]])
    a=stations[index-1]['center'];b=stations[min(index+1,len(stations)-1)]['center']
    return unit([b[0]-a[0],0,b[1]-a[1]])

def expected_ring(params,arm,index):
    station=arm['stations'][index];t=tangent(params,arm,index);r=station['radius'];x,z=station['center'];y=params['junction'][1]
    return [[x-t[2]*r*math.sin(math.tau*k/params['radial_segments']),y+r*math.cos(math.tau*k/params['radial_segments']),z+t[0]*r*math.sin(math.tau*k/params['radial_segments'])] for k in range(params['radial_segments'])]

def match_points(vertices,expected,used,label):
    result=[];worst=0.
    for target in expected:
        candidates=[(v,max(abs(p[i]-target[i]) for i in range(3))) for v,p in vertices.items() if max(abs(p[i]-target[i]) for i in range(3))<POSITION]
        assert len(candidates)==1,('count-checked branch vertex',label,target,len(candidates))
        v,error=candidates[0];assert v not in used,('ambiguous authored rings',label,v)
        used.add(v);result.append(v);worst=max(worst,error)
    return result,worst

def triangle_key(vertices):return tuple(sorted(vertices))

def subset_mesh(mesh,face_ids):
    faces={f:mesh['faces'][f] for f in face_ids};used={str(v) for f in faces.values() for v in f['vertices']}
    pairs={tuple(sorted((str(ring[i]),str(ring[(i+1)%len(ring)])))) for f in faces.values() for ring in loops(f) for i in range(len(ring))}
    return dict(vertices={v:p for v,p in mesh['vertices'].items() if v in used},faces=faces,edges={e:q for e,q in mesh['edges'].items() if tuple(sorted(map(str,q['vertices']))) in pairs})


def check_branch(params,mesh):
    """Mesh positions must already be expressed in the authored coordinate frame."""
    report=audit(mesh)
    assert report['boundary_edges']==0 and report['components']==1 and report['euler_characteristic']==2 and report['signed_volume']>0,('closed connected genus-zero branch solid',report)
    assert all(math.isfinite(x) for f in mesh['faces'].values() for uv in f['corner_uvs'] for x in uv),'nonfinite branch UV'
    n=params['radial_segments'];assert n>=4 and n%2==0 and len(params['arms'])==3
    vertices={str(v):p for v,p in mesh['vertices'].items()}
    faces={str(f):q for f,q in mesh['faces'].items()}
    triangles={triangle_key(map(str,f['vertices'])):id for id,f in faces.items() if len(f['vertices'])==3 and not f.get('hole_starts')}
    assert len(triangles)==len(faces), 'branch requires distinct triangular faces'
    used=set();rings=[];worst=0.;station_reports=[]
    for i,arm in enumerate(params['arms']):
        arm_rings=[]
        for j,s in enumerate(arm['stations']):
            ring,error=match_points(vertices,expected_ring(params,arm,j),used,f'arm {i} station {j}');worst=max(worst,error);arm_rings.append(ring)
            center=[s['center'][0],params['junction'][1],s['center'][1]];actual_center=[sum(vertices[v][k] for v in ring)/n for k in range(3)]
            assert max(abs(actual_center[k]-center[k]) for k in range(3))<POSITION,('station center',i,j)
            assert max(abs(length(sub(vertices[v],center))-s['radius']) for v in ring)<POSITION,('station radius',i,j)
            station_reports.append(dict(arm=i,station=j,matched_vertices=n,max_position_error=error))
        rings.append(arm_rings)
    removed=set();span_count=0
    for i,arm_rings in enumerate(rings):
        for j,(a,b) in enumerate(zip(arm_rings,arm_rings[1:])):
            # Fixed radial correspondence is an authored tube property. The
            # junction geometry itself is deliberately not regenerated here.
            expected={triangle_key(vs) for k in range(n) for vs in [(a[k],a[(k+1)%n],b[(k+1)%n]),(a[k],b[(k+1)%n],b[k])]}
            for key in expected:
                assert key in triangles,('missing/permuted arm span',i,j,key)
                f=triangles[key];assert f not in removed,('reused arm face',i,j);removed.add(f)
            span_count+=1
    cap_reports=[]
    for i,arm in enumerate(params['arms']):
        station=arm['stations'][-1];center=[station['center'][0],params['junction'][1],station['center'][1]]
        cap,error=match_points(vertices,[center],used,f'arm {i} cap center');cap=cap[0];ring=rings[i][-1];normal=tangent(params,arm,len(arm['stations'])-1);area=0.;normal_error=0.
        for k in range(n):
            key=triangle_key((ring[k],ring[(k+1)%n],cap));assert key in triangles,('missing branch end cap',i,k)
            fid=triangles[key];assert fid not in removed;removed.add(fid);f=faces[fid];a,b,c=[vertices[str(v)] for v in f['vertices']];v=cross(sub(b,a),sub(c,a));size=length(v)
            assert size>0 and dot(v,normal)>0,('branch cap orientation',i,k)
            normal_error=max(normal_error,length(cross(unit(v),normal)));area+=size/2
        expected_area=n/2*math.sin(math.tau/n)*station['radius']**2
        # Vertex positions are the frozen dimensional gate. Area error follows
        # from that positional bound; it is not an added fidelity claim.
        area_bound=POSITION*(2*n*station['radius']+n*POSITION)
        assert abs(area-expected_area)<area_bound,('branch cap area',i,area,expected_area)
        assert normal_error<POSITION/max(station['radius'],POSITION)*4,('branch cap normal',i,normal_error)
        cap_reports.append(dict(arm=i,kind='root' if i==0 else 'tip',actual_area=area,expected_area=expected_area,max_normal_cross_error=normal_error))
    # Remove analytically checked arm strips and caps. What remains must be a
    # connected pair-of-pants surface with exactly the three authored port loops.
    core_faces=set(faces)-removed;assert core_faces,'missing shared junction'
    core=subset_mesh(mesh,core_faces);core_report=audit(core)
    assert core_report['components']==1 and core_report['boundary_loops']==3 and core_report['boundary_edges']==3*n and core_report['euler_characteristic']==-1,('shared Y junction topology',core_report)
    incidence={}
    for f in core['faces'].values():
        vs=list(map(str,f['vertices']))
        for a,b in zip(vs,vs[1:]+vs[:1]):incidence.setdefault(tuple(sorted((a,b))),[]).append((a,b))
    boundary={pair for pair,uses in incidence.items() if len(uses)==1}
    expected_boundary={tuple(sorted((ring[0][k],ring[0][(k+1)%n]))) for ring in rings for k in range(n)}
    assert boundary==expected_boundary,'junction ports must share exact authored station edges'
    poles=[[params['junction'][0],params['junction'][1]+sign*params['junction_radius'],params['junction'][2]] for sign in [1,-1]]
    pole_ids,error=match_points(vertices,poles,used,'shared junction poles');worst=max(worst,error)
    for pole in pole_ids:
        assert pole in core['vertices'],'junction pole is not in shared core'
        link={}
        for f in core['faces'].values():
            vs=list(map(str,f['vertices']))
            if pole in vs:
                others=[v for v in vs if v!=pole];assert len(others)==2
                a,b=others;link.setdefault(a,set()).add(b);link.setdefault(b,set()).add(a)
        assert len(link)>=6 and all(len(v)==2 for v in link.values()),('shared pole manifold link',pole)
        seen=set();todo=[next(iter(link))]
        while todo:
            v=todo.pop()
            if v not in seen:seen.add(v);todo.extend(link[v]-seen)
        assert len(seen)==len(link),'disconnected junction pole fan'
    return dict(topology=report,station_rings=station_reports,max_station_position_error=worst,checked_arm_spans=span_count,caps=cap_reports,junction_topology=core_report,shared_poles=2,position_tolerance=POSITION,dimension_relative_fidelity_certified=False)
