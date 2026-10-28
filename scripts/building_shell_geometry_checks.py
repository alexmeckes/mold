"""Independent analytic surface/domain checks for the bounded building fixture."""
import math
from fractions import Fraction
from verify_environment_courtyard import points, upward, part_instance, signed_area, clip, plane_height
from verify_environment_access import downward, disjoint_surface
from verify_planar_offset_modeling import audit

POSITION=2e-4
AREA=1e-7
VOLUME=.002


def footprint_rectangles(c, overhang):
    o=overhang;l=c['main_length'];d=c['main_depth'];b=c['wing_width'];h=c['wing_length']
    return [(-o,b+o,-o,d+o),(b+o,l+o,-o,d+o),(-o,b+o,d+o,h+o)]


def rectangle_polygon(rect):
    x0,x1,y0,y1=rect
    return [[x0,y0],[x1,y0],[x1,y1],[x0,y1]]


def check_domain(triangles, rectangles):
    """Every actual triangle belongs to target; disjoint total area covers target."""
    disjoint_surface(triangles)
    total=0.
    for triangle in triangles:
        area=signed_area(triangle)
        assert area>0, ('nonpositive projected triangle',triangle)
        covered=0.
        for rectangle in rectangles:
            polygon=clip(triangle,rectangle_polygon(rectangle))
            if len(polygon)>=3:covered+=signed_area(polygon)
        assert abs(covered-area)<AREA, ('outside authored footprint',covered,area,triangle)
        total+=area
    expected=sum((x1-x0)*(y1-y0) for x0,x1,y0,y1 in rectangles)
    assert abs(total-expected)<AREA, ('footprint coverage',total,expected)
    return total


def roof_height(c,p):
    o=.375;x,y=p[0]+o,p[1]+o;d=c['main_depth']+2*o;b=c['wing_width']+2*o
    main=min(y,d-y);wing=min(x,b-x)
    rise=max(main,wing) if x<=b and y<=d else (wing if x<=b else main)
    return c['floor_elevation']+c['floor_height']+2.75+.25-c['roof_pitch']*o+c['roof_pitch']*rise


def roof_lines(c):
    # All tent switches, overlap boundaries and pairwise main/wing equalities.
    o=.375;d=c['main_depth']+2*o;b=c['wing_width']+2*o
    local=[(0,1,-d/2),(1,0,-b/2),(1,0,-b),(0,1,-d),
           (1,-1,0),(1,1,-d),(1,1,-b),(1,-1,d-b)]
    return [(a,b,c+o*(a+b)) for a,b,c in local]


def half_polygon(poly,line,sign):
    a,b,c=line;out=[]
    for p,q in zip(poly,poly[1:]+poly[:1]):
        dp=sign*(a*p[0]+b*p[1]+c);dq=sign*(a*q[0]+b*q[1]+c)
        if dp>=0:out.append(p)
        if dp*dq<0:
            t=dp/(dp-dq);out.append([p[k]+t*(q[k]-p[k]) for k in range(2)])
    return out


def surface_witnesses(triangle, lines):
    cells=[[p[:2] for p in triangle]]
    for line in lines:
        new=[]
        for poly in cells:
            for sign in [-1,1]:
                result=half_polygon(poly,line,sign)
                if len(result)>=3 and signed_area(result)>0:new.append(result)
        cells=new
    for poly in cells:
        yield from poly
        yield [sum(p[k] for p in poly)/len(poly) for k in range(2)]


def check_roof_surface(triangles,c):
    area=check_domain(triangles,footprint_rectangles(c,.375));worst=0.;count=0
    for triangle in triangles:
        for p in surface_witnesses(triangle,roof_lines(c)):
            worst=max(worst,abs(plane_height(triangle,p)-roof_height(c,p)));count+=1
    assert count and worst<POSITION, ('roof analytic overlay height',worst)
    return dict(projected_area=area,analytic_witnesses=count,max_height_error=worst)


def contains_point_exact(triangle, point):
    """Classify represented coordinates exactly; shared diagonals stay antisymmetric."""
    if any(point[k]<min(p[k] for p in triangle) or point[k]>max(p[k] for p in triangle) for k in range(2)):return False
    q=[Fraction(x) for x in point[:2]]
    for a,b in zip(triangle,triangle[1:]+triangle[:1]):
        ax,ay=map(Fraction,a[:2]);bx,by=map(Fraction,b[:2])
        if (bx-ax)*(q[1]-ay)-(by-ay)*(q[0]-ax)<0:return False
    return True


def check_roof_foundation_gables(spec,resolved):
    c=spec['controls'];checks=spec['checks'];roof,frame=part_instance(resolved,'roof')
    roof_report=check_roof_surface(upward(roof,frame),c)
    foundation,frame=part_instance(resolved,'foundation');rects=footprint_rectangles(c,.125)
    upper=upward(foundation,frame);lower=downward(foundation,frame)
    area=check_domain(upper,rects);check_domain(lower,rects)
    assert max(abs(p[2]-c['floor_elevation']) for t in upper for p in t)<POSITION
    assert max(abs(p[2]-(-.5+.015625*p[0]+.03125*p[1])) for t in lower for p in t)<POSITION
    expected_volume=sum((x1-x0)*(y1-y0)*(c['floor_elevation']+.5-.015625*(x0+x1)/2-.03125*(y0+y1)/2) for x0,x1,y0,y1 in rects)
    assert abs(audit(foundation['mesh'])['signed_volume']-expected_volume)<VOLUME, ('foundation analytic volume',expected_volume)
    gables={};surfaces=[]
    for name,span,fixed,axis in [('gable_left',c['main_depth'],0,0),('gable_right',c['main_depth'],c['main_length'],0),('gable_front',c['wing_width'],0,1),('gable_back',c['wing_width'],c['wing_length'],1)]:
        part,frame=part_instance(resolved,name);actual=list(points(part,frame).values());expected=[]
        profile=[(-.125,0),(span+.125,0),(span/2,c['roof_pitch']*(span/2+.125))]
        for sign in [-1,1]:
            for u,z in profile:
                q=[0,0,checks['wall_top']+z];q[axis]=fixed+sign*.125;q[1-axis]=u;expected.append(q)
        assert len(actual)==len(expected), ('gable vertex count',name,len(actual))
        remaining=actual[:]
        for q in expected:
            distance,i=min((max(abs(a-b) for a,b in zip(p,q)),i) for i,p in enumerate(remaining))
            assert distance<POSITION, ('gable authored prism',name,q,distance)
            remaining.pop(i)
        volume=.25*(span+.25)*c['roof_pitch']*(span/2+.125)/2
        assert abs(audit(part['mesh'])['signed_volume']-volume)<VOLUME, ('gable volume',name)
        gables[name]=dict(expected_volume=volume,matched_vertices=len(expected))
        surfaces.extend(upward(part,frame))
    walls,frame=part_instance(resolved,'upper_walls');wallpoints=list(points(walls,frame).values())
    expected_top=checks['wall_top']+c['roof_pitch']*.125
    assert abs(max(p[2] for p in wallpoints)-expected_top)<POSITION, 'upper wall roof allowance'
    surfaces.extend(upward(walls,frame))
    # All projected surface partitions are affine. Include roof breaklines, all
    # actual component edges and all pairwise authored top-plane equalities so the upper
    # envelope cannot hide a slit between sparse probes.
    lines=roof_lines(c)
    for t in surfaces:
        for a,b in zip(t,t[1:]+t[:1]):lines.append((a[1]-b[1],b[0]-a[0],a[0]*b[1]-b[0]*a[1]))
    pitch=c['roof_pitch'];base=checks['wall_top']+.125*pitch
    planes=[(0,0,base),(0,pitch,base),(0,-pitch,base+pitch*c['main_depth']),
            (pitch,0,base),(-pitch,0,base+pitch*c['wing_width'])]
    for i,a in enumerate(planes):
        for b in planes[:i]:lines.append(tuple(a[k]-b[k] for k in range(3)))
    # Canonical exact duplicates only; do not quantize authored controls.
    lines=list(dict.fromkeys(line for line in lines if line[0] or line[1]))
    worst_gap=0.;witnesses=0
    for t in surfaces:
        for p in surface_witnesses(t,lines):
            # This point comes from a subdivision of t; retain its own plane
            # despite harmless boundary roundoff in point-in-triangle tests.
            tops=[plane_height(t,p)]
            for candidate in surfaces:
                if contains_point_exact(candidate,p):tops.append(plane_height(candidate,p))
            assert tops, 'closure witness has no containing body'
            worst_gap=max(worst_gap,roof_height(c,p)-.25-max(tops));witnesses+=1
    assert worst_gap<POSITION, ('wall/gable roof slit',worst_gap)
    return dict(roof=roof_report,foundation=dict(projected_area=area,expected_volume=expected_volume),gables=gables,roof_closure=dict(witnesses=witnesses,max_gap=worst_gap,separate_bodies=True))
