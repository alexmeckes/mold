"""Independent authored-dimension and open-sheet checks; Python standard library only.

Inputs are ordinary serialized PolyMesh dictionaries in un-staged authored coordinates.
Frozen world-coordinate and UV tolerances: 2e-4. No volume or solid assumption.
"""
import math
from collections import defaultdict

POSITION = 2e-4
UV = 2e-4

def add(a,b): return [x+y for x,y in zip(a,b)]
def sub(a,b): return [x-y for x,y in zip(a,b)]
def scale(a,s): return [x*s for x in a]
def dot(a,b): return sum(x*y for x,y in zip(a,b))
def cross(a,b): return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def unit(a):
    n=math.hypot(*a)
    assert n>0 and math.isfinite(n), ('invalid authored direction',a)
    return scale(a,1/n)

def audit_sheet(mesh):
    vertices={str(k):v for k,v in mesh['vertices'].items()}
    faces=mesh['faces']; edges=defaultdict(list); adjacent=defaultdict(set)
    assert vertices and faces, 'empty sheet'
    assert all(len(q)==3 and all(math.isfinite(v) for v in q) for q in vertices.values()), 'nonfinite position'
    used=set()
    for face in faces.values():
        ids=[str(v) for v in face['vertices']]
        assert len(ids)==3 and len(set(ids))==3, 'nontriangle/degenerate sheet face'
        assert all(i in vertices for i in ids), 'missing vertex'
        uv=face['corner_uvs']
        assert len(uv)==3 and all(len(q)==2 and all(math.isfinite(v) and 0<=v<=1 for v in q) for q in uv), 'UV outside finite [0,1]'
        normal=cross(sub(vertices[ids[1]],vertices[ids[0]]),sub(vertices[ids[2]],vertices[ids[0]]))
        assert dot(normal,normal)>0, 'zero-area triangle'
        used.update(ids)
        for a,b in zip(ids,ids[1:]+ids[:1]):
            edges[tuple(sorted((a,b)))].append((a,b)); adjacent[a].add(b); adjacent[b].add(a)
    assert used==set(vertices), 'unused vertices'
    boundary=[]
    for incidences in edges.values():
        assert len(incidences) in (1,2), 'nonmanifold edge'
        if len(incidences)==2: assert incidences[0]==incidences[1][::-1], 'inconsistent winding'
        else: boundary.append(incidences[0])
    reached=set();todo=[next(iter(vertices))]
    while todo:
        v=todo.pop()
        if v not in reached: reached.add(v);todo.extend(adjacent[v]-reached)
    assert reached==set(vertices), 'disconnected sheet'
    assert len(vertices)-len(edges)+len(faces)==1, 'sheet Euler characteristic is not one'
    outgoing={};incoming={}
    for a,b in boundary:
        assert a not in outgoing and b not in incoming, 'branched boundary'
        outgoing[a]=b;incoming[b]=a
    assert outgoing and set(outgoing)==set(incoming), 'missing/open boundary chain'
    start=next(iter(outgoing));seen=set();v=start
    while v not in seen: seen.add(v);v=outgoing[v]
    assert v==start and seen==set(outgoing), 'multiple boundary loops'
    return dict(vertices=len(vertices),faces=len(faces),edges=len(edges),euler=1,boundary_loops=1,boundary_edges=len(boundary)),edges

def compare(mesh,points,triangles):
    report,edges=audit_sheet(mesh)
    remaining={str(k):q for k,q in mesh['vertices'].items()};mapping={};worst=0.
    assert len(remaining)==len(points), ('authored vertex count',len(remaining),len(points))
    for i,p in enumerate(points):
        error,key=min((max(abs(a-b) for a,b in zip(p,q)),k) for k,q in remaining.items())
        assert error<=POSITION, ('authored station/width/camber/tip position',i,error,p)
        worst=max(worst,error);mapping[i]=key;del remaining[key]
    actual={}
    for f in mesh['faces'].values():
        ids=tuple(str(i) for i in f['vertices']);key=frozenset(ids)
        assert key not in actual, 'duplicate triangle'
        actual[key]=(ids,f['corner_uvs'])
    assert len(actual)==len(triangles), ('authored triangle count',len(actual),len(triangles))
    for ids,uv in triangles:
        wanted=tuple(mapping[i] for i in ids);key=frozenset(wanted)
        assert key in actual, ('sheet chart connectivity',ids)
        got,actual_uv=actual.pop(key)
        assert any(got==wanted[j:]+wanted[:j] for j in range(3)), 'authored face orientation'
        expected_uv=dict(zip(wanted,uv))
        for v,q in zip(got,actual_uv): assert max(abs(a-b) for a,b in zip(q,expected_uv[v]))<=UV, ('authored UV chart',v,q,expected_uv[v])
    assert not actual, 'extra triangles'
    report['max_position_error']=worst
    return report,mapping,edges

def leaf_geometry(params):
    stations=[dict(s) for s in params['stations']]
    if params['tip']=='rounded':
        last=stations[-1];t=unit(sub(last['position'],stations[-2]['position']));radius=last['width']/2
        for i in range(1,5):
            angle=math.pi*i/8;c=0 if i==4 else math.cos(angle)
            stations.append(dict(position=add(last['position'],scale(t,radius*math.sin(angle))),width=last['width']*c,camber=last['camber']*c,twist=last['twist']))
    tangents=[unit(sub(b['position'],a['position'])) for a,b in zip(stations,stations[1:])]
    lengths=[0.]
    for a,b in zip(stations,stations[1:]):lengths.append(lengths[-1]+math.dist(a['position'],b['position']))
    width=unit(cross(tangents[0],unit(params['up'])));points=[];rows=[]
    for i,s in enumerate(stations):
        tangent=tangents[0] if i==0 else tangents[-1] if i==len(stations)-1 else unit(add(tangents[i-1],tangents[i]))
        width=unit(sub(width,scale(tangent,dot(width,tangent))))
        normal=unit(cross(width,tangent));w=add(scale(width,math.cos(s['twist'])),scale(normal,-math.sin(s['twist'])));n=unit(cross(w,tangent))
        if s['width']==0:row=[len(points)];points.append(s['position'])
        else:
            row=list(range(len(points),len(points)+3));points.extend([add(s['position'],scale(w,-s['width']/2)),add(s['position'],scale(n,s['camber'])),add(s['position'],scale(w,s['width']/2))])
        rows.append(row)
    triangles=[]
    for i,(a,b) in enumerate(zip(rows,rows[1:])):
        v,v1=lengths[i]/lengths[-1],lengths[i+1]/lengths[-1]
        for j in range(2):
            u,u1=j/2,(j+1)/2
            if len(b)==1:triangles.append(([a[j],a[j+1],b[0]],[[u,v],[u1,v],[.5,v1]]))
            else:triangles.extend([([a[j],a[j+1],b[j+1]],[[u,v],[u1,v],[u1,v1]]),([a[j],b[j+1],b[j]],[[u,v],[u1,v1],[u,v1]])])
    return points,triangles,rows

def check_leaf(params,mesh):
    points,triangles,rows=leaf_geometry(params)
    report,_,_=compare(mesh,points,triangles)
    report.update(authored_stations=len(params['stations']),represented_rows=len(rows),tip=params['tip'])
    return report

def frond_geometry(p):
    direction=unit(p['direction']);width=unit(cross(direction,unit(p['up'])));normal=unit(cross(width,direction))
    count=p['leaflet_pairs']*(1 if p['arrangement']=='paired' else 2);attachments=[];stations=[0.,1.]
    for i in range(count):
        t=0 if count==1 else i/(count-1);center=p['start_fraction']+(p['end_fraction']-p['start_fraction'])*t
        lo,hi=center-p['root_span']/(2*p['length']),center+p['root_span']/(2*p['length']);stations.extend([lo,hi]);factor=1+(p['taper']-1)*t
        for side in ([-1,1] if p['arrangement']=='paired' else [-1 if i%2==0 else 1]):attachments.append((lo,hi,side,factor))
    stations=sorted(set(stations))
    def center(s):return add(p['origin'],add(scale(direction,p['length']*s),scale(normal,4*p['arch']*s*(1-s))))
    points=[];rows=[];triangles=[];roots=[];tips=[]
    for s in stations:
        rows.append([len(points),len(points)+1]);points.extend([add(center(s),scale(width,-p['rachis_width']/2)),add(center(s),scale(width,p['rachis_width']/2))])
    for i,([a,b],[c,d]) in enumerate(zip(rows,rows[1:])):
        v,v1=stations[i:i+2];triangles.extend([([a,b,d],[[0,v],[1,v],[1,v1]]),([a,d,c],[[0,v],[1,v1],[0,v1]])])
    for lo,hi,side,factor in attachments:
        i,j=stations.index(lo),stations.index(hi);a,b=rows[i][int(side>0)],rows[j][int(side>0)];roots.append((a,b))
        q,r=points[a],points[b];tangent=unit(sub(r,q));up=unit(cross(width,tangent));root=scale(add(q,r),.5)
        axis=add(scale(width,side*math.cos(p['forward_angle'])),scale(tangent,math.sin(p['forward_angle'])))
        middle=add(add(root,scale(axis,p['leaflet_length']*factor/2)),scale(up,p['leaflet_camber']*factor))
        c,d,e=range(len(points),len(points)+3);points.extend([add(middle,scale(tangent,-p['leaflet_width']*factor/2)),add(middle,scale(tangent,p['leaflet_width']*factor/2)),add(root,scale(axis,p['leaflet_length']*factor))]);tips.append(e)
        if side<0:triangles.extend([([a,b,d],[[0,0],[1,0],[1,.5]]),([a,d,c],[[0,0],[1,.5],[0,.5]]),([c,d,e],[[0,.5],[1,.5],[.5,1]])])
        else:triangles.extend([([b,a,c],[[1,0],[0,0],[0,.5]]),([b,c,d],[[1,0],[0,.5],[1,.5]]),([d,c,e],[[1,.5],[0,.5],[.5,1]])])
    return points,triangles,roots,tips

def check_frond(params,mesh):
    points,triangles,roots,tips=frond_geometry(params)
    report,mapping,edges=compare(mesh,points,triangles)
    assert len(tips)==2*params['leaflet_pairs'], 'leaflet tip count'
    for a,b in roots:assert len(edges[tuple(sorted((mapping[a],mapping[b])))])==2, 'unshared leaflet root edge'
    for tip in tips:assert sum(mapping[tip] in map(str,f['vertices']) for f in mesh['faces'].values())==1, 'leaflet tip incidence'
    report.update(attached_leaflets=len(roots),pointed_tips=len(tips))
    return report
