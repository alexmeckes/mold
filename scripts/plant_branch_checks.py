"""Independent authored stations, open collars and shared-core graph verification."""
import math
from vegetation_branch_checks import (POSITION,sub,dot,cross,length,unit,match_points,triangle_key,subset_mesh)
from verify_planar_offset_modeling import audit,loops


def station_tangent(params,edge,index):
    nodes={n['name']:n for n in params['nodes']};ss=edge['stations']
    if index==0:
        node=nodes[edge['start']]
        return unit(sub(ss[0]['center'],node['position']) if node['kind']=='fork' else sub(ss[1]['center'],ss[0]['center']))
    if index==len(ss)-1:
        node=nodes[edge['end']]
        return unit(sub(node['position'],ss[-1]['center']) if node['kind']=='fork' else sub(ss[-1]['center'],ss[-2]['center']))
    return unit(sub(ss[index+1]['center'],ss[index-1]['center']))


def expected_station(params,edge,index):
    s=edge['stations'][index];t=station_tangent(params,edge,index);up=unit(s['up']);a=unit(sub(up,[q*dot(up,t) for q in t]));b=cross(t,a);n=params['radial_segments']
    return [[s['center'][k]+s['radius']*(a[k]*math.cos(math.tau*j/n)+b[k]*math.sin(math.tau*j/n)) for k in range(3)] for j in range(n)]


def boundary_pairs(mesh):
    counts={}
    for f in mesh['faces'].values():
        for ring in loops(f):
            ring=list(map(str,ring))
            for a,b in zip(ring,ring[1:]+ring[:1]):counts.setdefault(tuple(sorted((a,b))),[]).append((a,b))
    return {p for p,uses in counts.items() if len(uses)==1}


def collar_pairs(ring):return {tuple(sorted((ring[j],ring[(j+1)%len(ring)]))) for j in range(len(ring))}


def check_graph(params,mesh):
    """Check positions in original authored coordinates, with no source staging."""
    report=audit(mesh);nodes={n['name']:n for n in params['nodes']};forks=[n for n in params['nodes'] if n['kind']=='fork'];terminals=[n for n in params['nodes'] if n['kind']=='terminal'];opened=[n for n in terminals if not n['cap']];n=params['radial_segments']
    assert report['components']==1 and report['euler_characteristic']==2-len(opened) and report['boundary_loops']==len(opened) and report['boundary_edges']==n*len(opened),('branch graph topology',report)
    if not opened:assert report['signed_volume']>0,'closed branch graph volume'
    vertices={str(v):p for v,p in mesh['vertices'].items()};faces={str(v):f for v,f in mesh['faces'].items()};triangles={triangle_key(map(str,f['vertices'])):id for id,f in faces.items() if len(f['vertices'])==3 and not f.get('hole_starts')};assert len(triangles)==len(faces),'graph requires distinct triangular faces'
    assert all(math.isfinite(x) for f in faces.values() for uv in f['corner_uvs'] for x in uv),'graph UV finite'
    used=set();rings={};station_reports=[];ports={node:[] for node in nodes};worst=0.
    for edge in params['edges']:
        erings=[]
        for j,s in enumerate(edge['stations']):
            ring,error=match_points(vertices,expected_station(params,edge,j),used,(edge['name'],j));worst=max(worst,error);erings.append(ring)
            center=[sum(vertices[v][k] for v in ring)/n for k in range(3)];assert max(abs(center[k]-s['center'][k]) for k in range(3))<POSITION,('graph station center',edge['name'],j)
            assert max(abs(length(sub(vertices[v],s['center']))-s['radius']) for v in ring)<POSITION,('graph station radius',edge['name'],j)
            station_reports.append(dict(edge=edge['name'],station=j,count=n,max_position_error=error))
        rings[edge['name']]=erings;ports[edge['start']].append((edge,True,erings[0]));ports[edge['end']].append((edge,False,erings[-1]))
    removed=set()
    for edge in params['edges']:
        for a,b in zip(rings[edge['name']],rings[edge['name']][1:]):
            for j in range(n):
                for vs in [(a[j],a[(j+1)%n],b[(j+1)%n]),(a[j],b[(j+1)%n],b[j])]:
                    key=triangle_key(vs);assert key in triangles,('graph missing/permuted edge strip',edge['name'],key);f=triangles[key];assert f not in removed;removed.add(f)
    expected_open=set();cap_reports=[]
    for node in terminals:
        assert len(ports[node['name']])==1;edge,start,ring=ports[node['name']][0]
        if not node['cap']:expected_open.update(collar_pairs(ring));continue
        center,error=match_points(vertices,[node['position']],used,('terminal cap',node['name']));center=center[0];normal=station_tangent(params,edge,0 if start else len(edge['stations'])-1)
        if start:normal=[-x for x in normal]
        area=0.
        for j in range(n):
            key=triangle_key((ring[j],ring[(j+1)%n],center));assert key in triangles,('missing terminal cap',node['name'],j);f=triangles[key];assert f not in removed;removed.add(f);a,b,c=[vertices[str(v)] for v in faces[f]['vertices']];actual=cross(sub(b,a),sub(c,a));assert length(actual)>0 and dot(actual,normal)>0,('terminal cap orientation',node['name']);area+=length(actual)/2
        expected=n/2*math.sin(math.tau/n)*node['radius']**2;assert abs(area-expected)<POSITION*(2*n*node['radius']+n*POSITION),('terminal cap area',node['name'])
        cap_reports.append(dict(node=node['name'],actual_area=area,expected_area=expected))
    assert boundary_pairs(mesh)==expected_open,'only authored terminal collars may be open'
    core_ids=set(faces)-removed
    if not forks:assert not core_ids,'unexpected junction geometry in degree-one graph'
    core=subset_mesh(mesh,core_ids);core_report=audit(core)
    assert core_report['components']==len(forks) and core_report['euler_characteristic']==-len(forks) and core_report['boundary_loops']==3*len(forks),('graph separated fork cores',core_report)
    # Connected components of the remaining core are assigned through shared
    # pole positions, without regenerating a single fork seam or collar target.
    vertex_faces={}
    for id,f in core['faces'].items():
        for v in f['vertices']:vertex_faces.setdefault(str(v),set()).add(id)
    checked=set();fork_reports=[]
    for node in forks:
        normal=unit(node['normal']);expected=[[node['position'][k]+sign*node['radius']*normal[k] for k in range(3)] for sign in [1,-1]];poles,error=match_points(vertices,expected,used,('fork poles',node['name']));todo=list(vertex_faces.get(poles[0],[]));component=set()
        while todo:
            f=todo.pop()
            if f not in component:component.add(f);todo.extend(g for v in core['faces'][f]['vertices'] for g in vertex_faces[str(v)] if g not in component)
        assert component and not component.intersection(checked),'fork cores must be separate after stems are removed';checked.update(component);local=subset_mesh(core,component);local_report=audit(local)
        assert local_report['components']==1 and local_report['euler_characteristic']==-1 and local_report['boundary_loops']==3 and local_report['boundary_edges']==3*n,('fork pair-of-pants',node['name'],local_report)
        assert len(ports[node['name']])==3
        assert boundary_pairs(local)==set().union(*(collar_pairs(ring) for edge,start,ring in ports[node['name']])),('fork shared mouth identity',node['name'])
        for pole in poles:
            assert pole in local['vertices'],'both poles must belong to same fork core';link={}
            for f in local['faces'].values():
                vs=list(map(str,f['vertices']))
                if pole in vs:
                    a,b=[v for v in vs if v!=pole];link.setdefault(a,set()).add(b);link.setdefault(b,set()).add(a)
            assert len(link)>=6 and all(len(a)==2 for a in link.values()),('fork pole link',node['name']);seen=set();queue=[next(iter(link))]
            while queue:
                v=queue.pop()
                if v not in seen:seen.add(v);queue.extend(link[v]-seen)
            assert len(seen)==len(link),'fork pole must have one manifold fan'
        fork_reports.append(dict(node=node['name'],topology=local_report,matched_poles=2))
    assert checked==core_ids,'unassigned hidden junction geometry'
    return dict(topology=report,stations=station_reports,max_position_error=worst,forks=fork_reports,caps=cap_reports,open_collars=[n['name'] for n in opened],position_tolerance=POSITION,solid_volume_certified=not opened,dimension_relative_fidelity_certified=False)
