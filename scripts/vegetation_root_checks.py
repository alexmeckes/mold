"""Independent authored-ring checks for root-flare woodland parts (no engine calls)."""
import math
from verify_planar_offset_modeling import audit

POSITION_TOLERANCE = 2e-4
VOLUME_TOLERANCE = 2e-4
AREA_TOLERANCE = 2e-4


def _area(radii):
    return math.sin(math.tau / len(radii)) * sum(a*b for a,b in zip(radii,radii[1:]+radii[:1])) / 2


def _triangle_area_xy(points):
    a,b,c=points
    return ((b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]))/2


def _tetra(a,b,c):
    return (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6


def check_root(params, mesh, points_override=None):
    """Check a complete root-only mesh in authored coordinates, returning evidence.

    Optional points_override replaces positions only, keyed by string/int vertex ID.
    Assembly placement/staging must already have been removed by the caller.
    All tolerance constants above are fixed, not fitted to the resulting mesh.
    """
    vertices={str(k):list(v) for k,v in (points_override if points_override is not None else mesh['vertices']).items()}
    assert set(vertices)==set(map(str,mesh['vertices'])), 'root point override domain'
    local=dict(mesh,vertices=vertices)
    topology=audit(local)
    n=params['radial_segments']; rows=params['height_segments']; capped=params['cap_top']
    origin=params['origin']; height=params['height']; trunk=params['trunk_radius']
    assert 8<=n<=128 and 1<=rows<=16 and height>0 and trunk>0
    assert topology['components']==1, ('root components',topology)
    assert topology['boundary_loops']==(0 if capped else 1), ('root boundary loops',topology)
    assert topology['boundary_edges']==(0 if capped else n), ('root boundary edges',topology)
    assert topology['euler_characteristic']==(2 if capped else 1), ('root Euler characteristic',topology)
    assert len(vertices)==n*(rows+1)+1+int(capped), 'root vertex count'
    assert len(mesh['faces'])==2*n*rows+n*(1+int(capped)), 'root triangle count'
    base=[]
    for i in range(n):
        theta=math.tau*i/n
        reach=0.
        for lobe in params['lobes']:
            delta=math.atan2(math.sin(theta-lobe['angle']),math.cos(theta-lobe['angle']))
            if abs(delta)<lobe['angular_width']:
                reach+=lobe['reach']*(1+math.cos(math.pi*delta/lobe['angular_width']))/2
        base.append(params['base_radius']+reach)
    radii=[[trunk+(r-trunk)*(1-j/rows)**2 for r in base] for j in range(rows+1)]
    expected={}
    for j,ring in enumerate(radii):
        for i,r in enumerate(ring):
            theta=params['rotation']+math.tau*i/n
            expected[(j,i)]=[origin[0]+r*math.cos(theta),origin[1]+r*math.sin(theta),origin[2]+height*j/rows]
    expected['bottom']=list(origin)
    if capped:expected['top']=[origin[0],origin[1],origin[2]+height]
    remaining=dict(vertices); labels={}; matched={}; worst=0.
    for label,p in expected.items():
        error,key=min((max(abs(a-b) for a,b in zip(p,q)),key) for key,q in remaining.items())
        assert error<=POSITION_TOLERANCE, ('root authored ring/center mismatch',label,p,error)
        worst=max(worst,error);labels[key]=label;matched[label]=remaining.pop(key)
    assert not remaining
    bottom_area=top_area=0.; cap_counts={'bottom':0,'top':0}; side_count=0; seam_corners=0
    for face in mesh['faces'].values():
        ids=list(map(str,face['vertices'])); assert len(ids)==3 and not face.get('hole_starts'), 'root faces must be triangles'
        ll=[labels[k] for k in ids]; pp=[vertices[k] for k in ids]
        uv=face['corner_uvs']; assert len(uv)==3 and all(math.isfinite(x) for pair in uv for x in pair)
        if 'bottom' in ll or 'top' in ll:
            cap='bottom' if 'bottom' in ll else 'top'; level=0 if cap=='bottom' else rows
            assert all(label==cap or isinstance(label,tuple) and label[0]==level for label in ll), ('root cap station',ll)
            area=_triangle_area_xy(pp)
            assert area<0 if cap=='bottom' else area>0, ('root cap winding',cap,area)
            if cap=='bottom':bottom_area-=area
            else:top_area+=area
            cap_counts[cap]+=1
            for p,pair in zip(pp,uv):assert max(abs(pair[k]-(p[k]-origin[k])) for k in range(2))<=POSITION_TOLERANCE, 'root cap UV'
        else:
            assert all(isinstance(label,tuple) for label in ll)
            levels={label[0] for label in ll};angles={label[1] for label in ll}
            assert len(levels)==2 and max(levels)-min(levels)==1, ('root side height stations',ll)
            assert len(angles)==2 and ((max(angles)-min(angles)==1) or angles=={0,n-1}), ('root side angular stations',ll)
            for (j,i),pair in zip(ll,uv):
                expected_u=1. if i==0 and n-1 in angles else i/n
                assert abs(pair[0]-expected_u)<=POSITION_TOLERANCE and abs(pair[1]-j/rows)<=POSITION_TOLERANCE, ('root side UV',ll,pair)
                seam_corners+=int(expected_u==1.)
            side_count+=1
    assert cap_counts=={'bottom':n,'top':n if capped else 0}, ('root caps',cap_counts)
    assert side_count==2*n*rows and seam_corners==3*rows, ('root UV seam/cell counts',side_count,seam_corners)
    expected_bottom=_area(radii[0]); expected_top=_area(radii[-1])
    collar_center=[origin[0],origin[1],origin[2]+height]
    collar_area=sum(_triangle_area_xy([collar_center,matched[(rows,i)],matched[(rows,(i+1)%n)]]) for i in range(n))
    assert abs(bottom_area-expected_bottom)<=AREA_TOLERANCE, ('root base area',bottom_area,expected_bottom)
    assert abs(collar_area-expected_top)<=AREA_TOLERANCE, ('root collar area',collar_area,expected_top)
    if capped:assert abs(top_area-expected_top)<=AREA_TOLERANCE, ('root top area',top_area,expected_top)
    # Polygon cross-section area is quadratic for linearly interpolated adjacent
    # sampled rings. Simpson integration is exact for each sampled slab, and
    # avoids reproducing the constructor's side triangulation/tetrahedron loops.
    expected_volume=0.
    for lower,upper in zip(radii,radii[1:]):
        middle=[(a+b)/2 for a,b in zip(lower,upper)]
        expected_volume+=height/rows*(_area(lower)+4*_area(middle)+_area(upper))/6
    actual_volume=topology['signed_volume']
    if not capped:
        center=[origin[0],origin[1],origin[2]+height]
        actual_volume+=sum(_tetra(center,matched[(rows,i)],matched[(rows,(i+1)%n)]) for i in range(n))
    assert abs(actual_volume-expected_volume)<=VOLUME_TOLERANCE, ('root sampled volume',actual_volume,expected_volume)
    return dict(topology=topology,maximum_position_error=worst,matched_rings=rows+1,
                collar_vertices=n,side_triangles=side_count,uv_seam_corners=seam_corners,
                base_area=bottom_area,expected_base_area=expected_bottom,
                top_area=collar_area,top_cap_area=top_area,expected_top_area=expected_top,
                volume=actual_volume,expected_volume=expected_volume,cap_top=capped,
                position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE,
                volume_tolerance=VOLUME_TOLERANCE)
