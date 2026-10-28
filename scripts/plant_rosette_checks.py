"""Independent authored-station and connected-sheet oracle for plant_rosette."""
import math
from verify_planar_offset_modeling import audit

POSITION_TOLERANCE=2e-4
AREA_TOLERANCE=2e-4

def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def add(a,b):return [x+y for x,y in zip(a,b)]
def scale(a,s):return [x*s for x in a]
def area_xy(pp):return sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(pp,pp[1:]+pp[:1]))/2

def check_rosette(params,mesh,points_override=None):
    """Input mesh positions are in authored coordinates, with staging removed."""
    vertices={str(k):list(v) for k,v in (points_override if points_override is not None else mesh['vertices']).items()}
    assert set(vertices)==set(map(str,mesh['vertices']))
    topology=audit(dict(mesh,vertices=vertices))
    blades=params['blades'];b=len(blades);s=params['segments'];origin=params['origin'];radius=params['base_radius']
    assert topology['components']==1 and topology['boundary_loops']==1 and topology['euler_characteristic']==1, ('rosette disk',topology)
    assert topology['boundary_edges']==b*(2*s+1), ('rosette boundary count',topology)
    assert len(vertices)==1+b*(3*s+1) and len(mesh['faces'])==b*(4*s+1), 'rosette counts'
    expected={'center':origin};root_polygon=[]
    ordered=sorted(enumerate(blades),key=lambda pair:pair[1]['angle']%math.tau)
    for i,blade in ordered:
        angle=blade['angle']%math.tau;radial=[math.cos(angle),math.sin(angle),0.];transverse=[-radial[1],radial[0],0.]
        root_width=2*radius*math.sin(blade['spread']);root_distance=radius*math.cos(blade['spread'])
        root=add(origin,scale(radial,root_distance))
        for k in range(3):expected[(i,0,k)]=add(root,scale(transverse,(k-1)*root_width/2))
        root_polygon.extend([expected[(i,0,0)],expected[(i,0,2)]])
        for j in range(1,s+1):
            t=j/s;center=add(origin,add(scale(radial,root_distance+blade['lean']*t+blade['curl']*t*t),[0.,0.,blade['height']*t]))
            if j==s:expected[(i,j,1)]=center;continue
            tangent=add(scale(radial,blade['lean']+2*blade['curl']*t),[0.,0.,blade['height']]);tangent=scale(tangent,1/math.sqrt(sum(x*x for x in tangent)))
            # Rodrigues rotation about the meridian tangent, independently
            # expressing the transverse/normal frame used by authored stations.
            twist=blade['twist']*t
            width_axis=add(scale(transverse,math.cos(twist)),scale(cross(tangent,transverse),math.sin(twist)))
            normal=cross(tangent,width_axis)
            width=(1-2*t)*root_width+2*t*blade['width'] if t<=.5 else 2*(1-t)*blade['width']
            for k in range(3):expected[(i,j,k)]=add(center,add(scale(width_axis,(k-1)*width/2),scale(normal,blade['camber']*math.sin(math.pi*t) if k==1 else 0.)))
    remaining=dict(vertices);labels={};matched={};worst=0.
    for label,p in expected.items():
        error,key=min((max(abs(a-b) for a,b in zip(p,q)),key) for key,q in remaining.items())
        assert error<=POSITION_TOLERANCE, ('rosette authored station',label,p,error)
        labels[key]=label;matched[label]=key;remaining.pop(key);worst=max(worst,error)
    expected_blade_triangles={}
    for i in range(b):
        for j in range(s):
            for k in range(2):
                if j+1==s:
                    labels_for_triangles=[[(i,j,k+1),(i,j,k),(i,s,1)]]
                else:
                    labels_for_triangles=[[(i,j,k+1),(i,j,k),(i,j+1,k)],[(i,j,k+1),(i,j+1,k),(i,j+1,k+1)]]
                for triangle in labels_for_triangles:
                    wanted=tuple(matched[label] for label in triangle)
                    key=frozenset(wanted);assert key not in expected_blade_triangles
                    expected_blade_triangles[key]=wanted
    incidence={};base_area=0.;base_count=side_count=0;per_blade=[0]*b
    for face in mesh['faces'].values():
        ids=list(map(str,face['vertices']));ll=[labels[k] for k in ids];uv=face['corner_uvs']
        assert len(ids)==3 and len(uv)==3 and not face.get('hole_starts')
        for a,c in zip(ids,ids[1:]+ids[:1]):incidence.setdefault(tuple(sorted((a,c))),[]).append((a,c))
        if 'center' in ll:
            assert all(label=='center' or label[1]==0 for label in ll), ('rosette base triangle',ll)
            pp=[vertices[k] for k in ids];area=area_xy(pp);assert area>0;base_area+=area;base_count+=1
            assert area_xy(uv)>0, ('rosette base reversed/collapsed UV chart',ll)
            for point,pair in zip(pp,uv):assert max(abs(pair[k]-(point[k]-origin[k])) for k in range(2))<=POSITION_TOLERANCE, 'rosette base UV'
        else:
            assert len({label[0] for label in ll})==1, ('rosette blade identity',ll)
            blade=ll[0][0];stations={label[1] for label in ll};assert len(stations)==2 and max(stations)-min(stations)==1, ('rosette blade station connection',ll)
            key=frozenset(ids)
            assert key in expected_blade_triangles, ('rosette strip/tip correspondence',ll)
            wanted=expected_blade_triangles.pop(key)
            assert any(tuple(ids)==wanted[j:]+wanted[:j] for j in range(3)), ('rosette blade authored orientation',ll)
            uv_area=(uv[1][0]-uv[0][0])*(uv[2][1]-uv[0][1])-(uv[1][1]-uv[0][1])*(uv[2][0]-uv[0][0])
            assert uv_area<0, ('rosette blade reversed/collapsed UV chart',ll,uv_area)
            for label,pair in zip(ll,uv):assert abs(pair[0]-label[2]/2)<=POSITION_TOLERANCE and abs(pair[1]-label[1]/s)<=POSITION_TOLERANCE, ('rosette blade UV',label,pair)
            per_blade[blade]+=1;side_count+=1
    assert not expected_blade_triangles, 'missing rosette strip/tip triangles'
    assert base_count==3*b and per_blade==[4*s-2]*b
    for i in range(b):
        for k in range(2):
            pair=tuple(sorted((matched[(i,0,k)],matched[(i,0,k+1)])))
            assert len(incidence[pair])==2, ('rosette root not edge welded',i,k)
    expected_area=area_xy(root_polygon)
    assert abs(base_area-expected_area)<=AREA_TOLERANCE, ('rosette base area',base_area,expected_area)
    tips=[vertices[matched[(i,s,1)]] for i in range(b)]
    return dict(topology=topology,maximum_position_error=worst,base_area=base_area,
                expected_base_area=expected_area,shared_attachment_edges=2*b,
                blade_triangles=side_count,per_blade_triangles=per_blade,tips=tips,
                position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE)
