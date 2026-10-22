#!/usr/bin/env python3
"""Independent analytic fit, volume and retained/generated attribute checks."""
import argparse,json,math
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory;F=Path(__file__).resolve().parent
contract=json.loads((F/'geometry-contract.json').read_text())
def rings(m,f):
 s=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
 return [[m['vertices'][str(v)] for v in f['vertices'][lo:hi]] for lo,hi in zip(s,s[1:])]
def area(r):return abs(sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(r,r[1:]+r[:1]))/2)
def volume(m):
 total=0
 for f in m['faces'].values():
  for r in rings(m,f):
   a=r[0]
   for b,c in zip(r[1:],r[2:]):total+=sum([a[0]*(b[1]*c[2]-b[2]*c[1]),a[1]*(b[2]*c[0]-b[0]*c[2]),a[2]*(b[0]*c[1]-b[1]*c[0])])/6
 return total
# Fixture-specific channel-relative bound, independently computed from original
# box top UV1 extrema. Input-affinity and individual sample checks do not imply
# a universal error bound after arbitrary chains of modeling operations.
uv1_bound=2e-6*4.75
max_fit=0.;max_volume=0.;max_uv1=0.;max_uv0=0.;results=[]
def near(a,b,t=3e-6):
 global max_fit
 e=abs(a-b);max_fit=max(max_fit,e);assert e<t,(a,b,e)
def ring_at(m,z):
 result=[(fid,f) for fid,f in m['faces'].items() if all(abs(m['vertices'][str(v)][2]-z)<1e-6 for v in f['vertices'])]
 assert len(result)==1,(z,len(result));return result[0]
def fit(outline,inner,d):
 # Associate each represented miter corner to its original footprint corner.
 chosen=[]
 for i,a in enumerate(outline):
  q=min(inner,key=lambda p:math.dist(p[:2],a[:2]));chosen.append(tuple(q))
  for j,k in [((i-1)%len(outline),i),(i,(i+1)%len(outline))]:
   b,c=outline[j],outline[k];dx,dy=c[0]-b[0],c[1]-b[1]
   actual=(dx*(q[1]-b[1])-dy*(q[0]-b[0]))/math.hypot(dx,dy);near(actual,d)
 assert len(set(chosen))==len(outline)
for label,half,gap in [('default',2.25,.05),('resized',2.5,.075)]:
 assembly=json.loads((D/f'assembly-gpu-{label}.json').read_text());body=assembly['parts']['body']['mesh'];cover=assembly['parts']['cover']['mesh'];gasket=assembly['parts']['gasket']['mesh']
 frames={i['name']:i['frame'] for i in assembly['instances']}
 assert set(frames)=={'body','cover','gasket'}
 for name,z in [('body',0),('cover',-2),('gasket',-4)]:
  assert frames[name]['rotation']==[[1,0,0],[0,1,0],[0,0,1]]
  assert frames[name]['translation']==[0,0,z]
 outline=[[x*half,y,1.5] for x,y in contract['profile_points']]
 lip_id,lip=ring_at(body,1.25);lip_rings=rings(body,lip);assert len(lip_rings)==2
 outer,aperture=lip_rings;fit(outline,outer,0);fit(outline,aperture,.3)
 top_id,top=ring_at(cover,3.45);base_id,base=ring_at(cover,3.3)
 top_ring=rings(cover,top)[0];fit(outline,top_ring,gap)
 near(min(v[2] for v in cover['vertices'].values())-2,1.3)
 near(max(v[2] for v in cover['vertices'].values())-2,1.45)
 near(min(v[2] for v in gasket['vertices'].values())-4,1.25)
 near(max(v[2] for v in gasket['vertices'].values())-4,1.3)
 # Gasket top/bottom are segmented rings; collect distinct XY and split them
 # by signed distance to original mouth edges, independent of engine offsets.
 points=list({tuple(v[:2]) for v in gasket['vertices'].values()});outer_g=[];inner_g=[]
 for q in points:
  ds=[]
  for b,c in zip(outline,outline[1:]+outline[:1]):
   dx,dy=c[0]-b[0],c[1]-b[1];ds.append((dx*(q[1]-b[1])-dy*(q[0]-b[0]))/math.hypot(dx,dy))
  d=min(ds)
  if abs(d-gap)<1e-6:outer_g.append(q)
  else:near(d,gap+.12);inner_g.append(q)
 assert len(outer_g)==len(inner_g)==8;fit(outline,outer_g,gap);fit(outline,inner_g,gap+.12)
 # Recover cyclic inner gasket order from corresponding mouth corners.
 inner_g=[min(inner_g,key=lambda q:math.dist(q,a[:2])) for a in outline]
 status=[f for f in body['faces'].values() if 'status_slot' in f.get('hole_names',[])][0]
 status_ring=rings(body,status)[1+status['hole_names'].index('status_slot')]
 expected_slot=[]
 for k in range(2):
  for j in range(5):
   angle=math.radians(-90+180*(k+j/4))
   expected_slot.append([-3.1-.15*math.sin(angle),(.85 if k==0 else -.85)+.15*math.cos(angle),1.5])
 assert len(status_ring)==10
 assert max(min(math.dist(q,p) for p in expected_slot) for q in status_ring)<1e-6
 status_floor_id,status_floor=ring_at(body,1.375)
 actual_floor=rings(body,status_floor)[0]
 assert len(actual_floor)==10
 assert max(min(math.dist(q[:2],p[:2]) for p in expected_slot) for q in actual_floor)<1e-6
 expected_body=8*6*3-7*5*2.5-area(expected_slot)*.125-area(outline)*.25-area(aperture)*.25
 expected_cover=area(top_ring)*.15;expected_gasket=(area(top_ring)-area(inner_g))*.05
 for name,m,expected in [('body',body,expected_body),('cover',cover,expected_cover),('gasket',gasket,expected_gasket)]:
  error=abs(volume(m)-expected);max_volume=max(max_volume,error);assert error<2e-5,(name,volume(m),expected)
 # All new cap samples on the entry plane follow the authored affine UV1;
 # extrusion changes position but preserves that source field on both cover caps.
 entry_id=next(fid for fid,f in body['faces'].items() if 'panel_recess' in f.get('hole_names',[]))
 exit_id=next(fid for fid,f in body['faces'].items() if 'panel_aperture' in f.get('hole_names',[]) and fid!=lip_id)
 for m,fid in [(cover,top_id),(cover,base_id),(body,lip_id),(body,entry_id),(body,status_floor_id),(body,exit_id)]:
  f=m['faces'][fid]
  for k,v in enumerate(f['vertices']):
   x,y,_=m['vertices'][str(v)];expected=[x+.125*y+.25*1.5,.125*x+y+.25*1.5]
   uv0=[(x+4)/8,(y+3)/6]
   if m is body and fid==exit_id:
    # Attributed region inset preserves old corner values while changing width;
    # extrusion then preserves that chart at z=1, including its original z=-1.5 term.
    ox,oy=x*8/7,y*6/5;expected=[ox+.125*oy-.375,.125*ox+oy-.375];uv0=[(y+2.5)/5,(x+3.5)/7]
   uv0err=max(abs(a-b) for a,b in zip(uv0,f['corner_uvs'][k]));max_uv0=max(max_uv0,uv0err);assert uv0err<3e-6
   err=max(abs(a-b) for a,b in zip(expected,m['game_attributes']['uv1'][fid][k]));max_uv1=max(max_uv1,err);assert err<uv1_bound,(label,fid,err)
 for m in [body,cover,gasket]:
  for colors in m['game_attributes']['colors'].values():
   for color in colors:assert max(abs(a-b) for a,b in zip(color,[.22,.3,.38,1]))<3e-6
 results.append(dict(variant=label,expected_body_volume=expected_body,expected_cover_volume=expected_cover,expected_gasket_volume=expected_gasket,hatch_gap=gap,support_width=.3-gap,clear_aperture=True,cover_gasket_lip_contact=True))
report=dict(status='pass',variants=results,max_fit_error=max_fit,max_volume_error=max_volume,max_cap_uv1_error=max_uv1,fixture_uv1_bound=uv1_bound,max_cap_uv0_error=max_uv0,actual_assembly_placements_verified=True,independent_slot_footprint_and_depth=True,independent_analytic_volumes=True,independent_edge_normal_offsets=True,original_affine_cap_field_preserved=True,source_colors_preserved=True,scope='Static paired-face wall, miter clearance/support, cover/gasket/lip contact and analytic volumes; UV field bound is fixture-specific, not a universal chained-transfer guarantee; no fastening, seal simulation or removal-path guarantee.')
(D/'independent-geometry-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
