"""Independent authored asymmetric-outline checks for open shaped-leaf sheets.

No engine imports. World-coordinate and UV comparison tolerances are frozen at 2e-4.
Input positions must already be restored to the authored (un-staged) coordinates.
"""
import math
from vegetation_leaf_checks import add, sub, scale, dot, cross, unit, compare, POSITION as BASE_POSITION

POSITION = 2e-4
assert POSITION == BASE_POSITION

def shaped_leaf_geometry(p):
    """Derive physical margin/ridge landmarks and UV charts from authored controls."""
    stations=p['stations'];rows=[dict(stations[0])]
    indexed=sorted(enumerate(p.get('outline',[])),key=lambda item:(item[1]['span'],item[1]['fraction']))
    for span,(a,b) in enumerate(zip(stations,stations[1:])):
        for _,s in indexed:
            if s['span']!=span:continue
            t=s['fraction']
            rows.append(dict(position=[a['position'][k]+(b['position'][k]-a['position'][k])*t for k in range(3)],left_width=s['left_width'],right_width=s['right_width'],camber=a['camber']+(b['camber']-a['camber'])*t,twist=a['twist']+(b['twist']-a['twist'])*t))
        rows.append(dict(b))
    if p['tip']=='rounded':
        last=stations[-1];t=unit(sub(last['position'],stations[-2]['position']));radius=(last['left_width']+last['right_width'])/2
        for i in range(1,5):
            angle=math.pi*i/8;c=0 if i==4 else math.cos(angle)
            rows.append(dict(position=add(last['position'],scale(t,radius*math.sin(angle))),left_width=last['left_width']*c,right_width=last['right_width']*c,camber=last['camber']*c,twist=last['twist']))
    tangents=[unit(sub(b['position'],a['position'])) for a,b in zip(rows,rows[1:])]
    distance=[0.]
    for a,b in zip(rows,rows[1:]):distance.append(distance[-1]+math.dist(a['position'],b['position']))
    width=unit(cross(tangents[0],unit(p['up'])));points=[];ids=[];ridge_uv=[]
    for i,row in enumerate(rows):
        tangent=tangents[0] if i==0 else tangents[-1] if i==len(rows)-1 else unit(add(tangents[i-1],tangents[i]))
        width=unit(sub(width,scale(tangent,dot(width,tangent))));normal=unit(cross(width,tangent))
        w=add(scale(width,math.cos(row['twist'])),scale(normal,-math.sin(row['twist'])));normal=unit(cross(w,tangent))
        left,right=row['left_width'],row['right_width']
        if left==right==0:
            ids.append([len(points)]);points.append(row['position']);ridge_uv.append(.5)
        else:
            ids.append(list(range(len(points),len(points)+3)))
            points.extend([add(row['position'],scale(w,-left)),add(row['position'],scale(normal,row['camber'])),add(row['position'],scale(w,right))]);ridge_uv.append(left/(left+right))
    triangles=[]
    for i,(a,b) in enumerate(zip(ids,ids[1:])):
        v,v1=distance[i]/distance[-1],distance[i+1]/distance[-1];u=[0,ridge_uv[i],1];u1=[0,ridge_uv[i+1],1]
        for j in range(2):
            if len(b)==1:triangles.append(([a[j],a[j+1],b[0]],[[u[j],v],[u[j+1],v],[.5,v1]]))
            else:triangles.extend([([a[j],a[j+1],b[j+1]],[[u[j],v],[u[j+1],v],[u1[j+1],v1]]),([a[j],b[j+1],b[j]],[[u[j],v],[u1[j+1],v1],[u1[j],v1]])])
    return points,triangles,rows

def check_shaped_leaf(params,mesh):
    points,triangles,rows=shaped_leaf_geometry(params)
    report,_,_=compare(mesh,points,triangles)
    for face in mesh['faces'].values():
        a,b,c=face['corner_uvs']
        assert (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])>0, 'collapsed or reversed UV band' 
    report.update(authored_stations=len(params['stations']),outline_samples=len(params.get('outline',[])),sampled_rows=len(rows),tip=params['tip'],position_tolerance=POSITION,max_left_width=max(r['left_width'] for r in rows),max_right_width=max(r['right_width'] for r in rows))
    return report
