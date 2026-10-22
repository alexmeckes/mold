#!/usr/bin/env python3
"""Independent fixture volume, cross-section, feature size and seating checks."""
import argparse
import json
import math
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument('directory', type=Path)
a = parser.parse_args()
D = a.directory
F = Path(__file__).resolve().parent
contract = json.loads((F/'geometry-contract.json').read_text())

def area(points):
    return sum(x[0]*y[1]-y[0]*x[1] for x,y in zip(points,points[1:]+points[:1]))/2

def ccw(points):
    return points if area(points)>0 else points[::-1]

def offset(points, distance):
    """Intersect outward-shifted support lines; independent of engine miter code."""
    lines=[]
    for a,b in zip(points,points[1:]+points[:1]):
        length=math.dist(a,b)
        n=[(b[1]-a[1])/length,(a[0]-b[0])/length]
        lines.append((n,sum(n[k]*a[k] for k in range(2))+distance))
    result=[]
    for (a,c),(b,d) in zip(lines[-1:]+lines[:-1],lines):
        determinant=a[0]*b[1]-a[1]*b[0]
        result.append([(c*b[1]-a[1]*d)/determinant,(a[0]*d-c*b[0])/determinant])
    return result

def round_delta(points, width, inward=False):
    """Exact Simpson integral of the sampled polygon cross-section's quadratic area."""
    samples=[(width*(1-math.cos(i*math.pi/6)),width*(1-math.sin(i*math.pi/6))) for i in range(4)]
    sign=-1 if inward else 1
    total=0
    for (z0,r0),(z1,r1) in zip(samples,samples[1:]):
        total+=(z1-z0)*(area(offset(points,sign*r0))+4*area(offset(points,sign*(r0+r1)/2))+area(offset(points,sign*r1)))/6
    return total-area(points)*width

def rings(mesh,face):
    starts=[0]+face.get('hole_starts',[])+[len(face['vertices'])]
    return [[mesh['vertices'][str(v)] for v in face['vertices'][lo:hi]] for lo,hi in zip(starts,starts[1:])]

def volume(mesh):
    total=0
    for f in mesh['faces'].values():
        for r in rings(mesh,f):
            a=r[0]
            for b,c in zip(r[1:],r[2:]):
                total+=(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6
    return total

reports=[]
for label,half,gap,w,height,groove in [('default',2.25,.05,.02,.2,.12),('resized',2.5,.075,.025,.3,.18)]:
    assembly=json.loads((D/f'assembly-gpu-{label}.json').read_text())
    roles=json.loads((D/f'roles-gpu-{label}.json').read_text())
    body=assembly['parts']['body']['mesh']
    def role(name):
        ids=[str(r['entity']['id']) for r in roles[name]['references']]
        assert ids
        return [(i,body['faces'][i]) for i in ids]
    outline=ccw([[x*half,y] for x,y in contract['profile_points']])
    aperture=offset(outline,-.3)
    status=ccw([[-3.1-.15*math.sin(math.radians(-90+180*(k+j/4))),(.85 if k==0 else -.85)+.15*math.cos(math.radians(-90+180*(k+j/4)))] for k in range(2) for j in range(5)])
    status_removed=area(status)*.125+round_delta(status,w)+round_delta(status,w,True)
    groove_length=4.7+math.hypot(.3,.3)
    rib_length=3+math.hypot(.3,.3)
    expected=8*6*3-7*5*2.5-status_removed-area(outline)*.25-area(aperture)*.25-round_delta(aperture,.025)+2*.6*.6*height-groove*groove_length*.08+.16*rib_length*.2
    error=abs(volume(body)-expected)
    assert error<3e-5,(label,'body volume',volume(body),expected,error)
    # Independent endpoint caps: exact footprint area and explicit displacement.
    field_error=0
    for name,z,expected_area,source_z in [('pad_0.cap',1.5+height,.36,1.5),('pad_1.cap',1.5+height,.36,1.5),('panel_line.floor',1.42,groove*groove_length,1.5),('underside_rib.cap',.8,.16*rib_length,1.)]:
        [(fid,f)]=role(name)
        points=rings(body,f)[0]
        assert max(abs(v[2]-z) for v in points)<2e-6
        assert abs(abs(area([v[:2] for v in points]))-expected_area)<3e-6
        # Top cap/floor samples retain the top support's original affine UV1.
        if source_z==1.5:
            for p,uv in zip(points,body['game_attributes']['uv1'][fid]):
                expected_uv=[p[0]+.125*p[1]+.25*1.5,.125*p[0]+p[1]+.25*1.5]
                field_error=max(field_error,*[abs(uv[k]-expected_uv[k]) for k in range(2)])
    assert field_error<1.5e-5,(label,'UV1 field',field_error)
    assert len(role('status_mouth.finish_faces'))==30
    assert len(role('status_floor.finish_faces'))==30
    assert len(role('lip_finish.finish_faces'))==24
    # Finished lip still has a flat support annulus beneath the entire gasket.
    lip=[f for f in body['faces'].values() if 'panel_aperture' in f.get('hole_names',[]) and all(abs(body['vertices'][str(v)][2]-1.25)<2e-6 for v in f['vertices'])]
    assert len(lip)==1
    outer,inner=rings(body,lip[0]);expected_inner=offset(aperture,.025)
    assert max(min(math.dist(p[:2],q) for q in expected_inner) for p in inner)<2e-6
    cover=assembly['parts']['cover']['mesh'];gasket=assembly['parts']['gasket']['mesh']
    inner_gasket=offset(outline,-gap-.12)
    assert .3-.025>gap+.12
    for name,mesh,delta,lo,hi in [('cover',cover,2,1.3,1.45),('gasket',gasket,4,1.25,1.3)]:
        assert abs(min(v[2] for v in mesh['vertices'].values())-delta-lo)<2e-6
        assert abs(max(v[2] for v in mesh['vertices'].values())-delta-hi)<2e-6
    assert abs(volume(cover)-area(offset(outline,-gap))*.15)<3e-6
    assert abs(volume(gasket)-(area(offset(outline,-gap))-area(inner_gasket))*.05)<3e-6
    reports.append(dict(variant=label,body_volume_error=error,max_generated_top_uv1_field_error=field_error,cap_areas_heights=True,finish_counts=True,gasket_flat_support_margin=.3-.025-gap-.12,cover_gasket_seating=True))
report=dict(status='pass',independent_polygon_volume_and_offset_integrals=True,variants=reports)
(D/'independent-geometry.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
