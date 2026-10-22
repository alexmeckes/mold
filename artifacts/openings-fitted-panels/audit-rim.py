#!/usr/bin/env python3
"""Independent signed boundary-volume and circular cross-section receiver audit."""
import argparse,json,math
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory

def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def volume(mesh,faces):
 total=0.
 for f in faces:
  starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
  for lo,hi in zip(starts,starts[1:]):
   points=[mesh['vertices'][str(v)] for v in f['vertices'][lo:hi]]
   for i in range(1,len(points)-1):total+=dot(points[0],cross(points[i],points[i+1]))/6
 return total
rows=[]
for variant,length,depth,width in [('default',5.,.45,.07),('resized',5.4,.5,.08)]:
 for backend in ['gpu','reference']:
  name=('mesh.json' if backend=='gpu' else 'reference-mesh.json') if variant=='default' else ('resized-mesh.json' if backend=='gpu' else 'resized-reference-mesh.json')
  mesh=json.loads((D/name).read_text());faces=[f for f in mesh['faces'].values() if f['material'] in [0,1]]
  actual=volume(mesh,faces);removed=0.;A,B=1.35,.65
  for i in range(4):
   t0=i*math.pi/8;t1=(i+1)*math.pi/8;a=width*(1-math.sin(t0));b=width*(1-math.sin(t1));dz=width*(math.cos(t0)-math.cos(t1))
   removed+=dz*((A+B)*(a+b)+4*(a*a+a*b+b*b)/3)
  expected=(length*1.9-A*B)*depth-removed
  assert abs(actual-expected)<1e-5,(actual,expected)
  rim_vertices={v for f in faces if f['material']==1 for v in f['vertices']};assert len(rim_vertices)==20
  corners=[(x,y) for x in [-1.25-A/2,-1.25+A/2] for y in [.15-B/2,.15+B/2]]
  max_error=0.
  for v in rim_vertices:
   x,y,z=mesh['vertices'][str(v)];cx,cy=min(corners,key=lambda c:(x-c[0])**2+(y-c[1])**2);offset=abs(x-cx);drop=depth-z
   assert abs(offset-abs(y-cy))<2e-6
   error=abs(math.hypot(offset-width,drop-width)-width);assert error<2e-6;max_error=max(max_error,error)
  rows.append(dict(variant=variant,backend=backend,signed_volume=actual,analytic_polygonal_profile_volume=expected,removed_volume=removed,max_profile_radius_error=max_error,miter_ring_vertices=len(rim_vertices)))
report=dict(status='pass',method='Oriented planar ring boundary integral (holes subtract), independently integrated polygonal aperture cross-sections and circle radius at shared miter-ring vertices.',rows=rows)
(D/'independent-rim-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
