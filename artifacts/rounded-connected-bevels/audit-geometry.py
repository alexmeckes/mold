#!/usr/bin/env python3
"""Independent source-face setback, cylindrical section and affine-channel audit.

No mesh-model, planner, triangulator, or model-generated expectations are imported.
The cylinder center follows the two source face planes, width and their angle.
"""
import argparse,json,math
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory
F=Path(__file__).resolve().parent;C=json.loads((F/'geometry-contract.json').read_text());P=json.loads((F/'housing-program.json').read_text())
def sub(a,b):return [x-y for x,y in zip(a,b)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def mul(v,s):return [x*s for x in v]
def add(a,b):return [x+y for x,y in zip(a,b)]
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def norm(v):return math.sqrt(dot(v,v))
def unit(v):return mul(v,1/norm(v))
def face_normal(m,f):
 q=[m['vertices'][str(v)] for v in f['vertices']];n=[0.,0.,0.]
 for i in range(1,len(q)-1):n=add(n,cross(sub(q[i],q[0]),sub(q[i+1],q[0])))
 return unit(n)
def volume(m):
 total=0.
 for f in m['faces'].values():
  starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
  for lo,hi in zip(starts,starts[1:]):
   q=[m['vertices'][str(v)] for v in f['vertices'][lo:hi]]
   total+=sum(dot(q[0],cross(q[i],q[i+1]))/6 for i in range(1,len(q)-1))
 return total
rows=[];max_arc=0.;max_uv=0.;max_setback=0.;max_envelope_error=0.;max_uv0=0.;generated_patches=0
for backend in ['gpu','reference']:
 for variant in ['default','resized']:
  resolved=json.loads((D/f'rounded-assembly-{backend}-{variant}.json').read_text());baseline=json.loads((D/('baseline-assembly.json' if variant=='default' else 'baseline-resized-assembly.json')).read_text())
  m=resolved['parts']['housing_mesh']['mesh'];s=baseline['parts']['housing_mesh']['mesh'];values={k:v['value'] for k,v in P['parameters'].items()}
  if variant=='resized':values.update(C['changed_parameters'])
  width=values['bevel_width'];segments=4
  incidence={}
  for fid,f in s['faces'].items():
   for v,w in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1]):incidence.setdefault(tuple(sorted([v,w])),[]).append(fid)
  assert len(incidence)==27 and all(len(f)==2 for f in incidence.values())
  points=list(m['vertices'].values());edge_rows=[]
  for pair,fs in incidence.items():
   p0,p1=[s['vertices'][str(v)] for v in pair];direction=unit(sub(p1,p0));length=norm(sub(p1,p0));n0,n1=[face_normal(s,s['faces'][f]) for f in fs];cos=max(-1,min(1,dot(n0,n1)));angle=math.acos(cos)
   assert 1e-6<angle<math.pi-1e-6
   radius=width/math.tan(angle/2)
   ring=s['faces'][fs[0]]['vertices']
   a0,b0=next((v,w) for v,w in zip(ring,ring[1:]+ring[:1]) if tuple(sorted([v,w]))==pair)
   along=unit(sub(s['vertices'][str(b0)],s['vertices'][str(a0)]))
   interior_conormal=cross(n0,along)
   signed_dihedral=dot(interior_conormal,n1)
   assert abs(signed_dihedral)>1e-6
   sign=-math.copysign(1,signed_dihedral)
   center=mul(add(n0,n1),-sign*radius/(1+cos));errors=[]
   # Source winding determines convex/reentrant side. Projection removes only
   # the axial cutback chosen by junction planning, not the radial circle side.
   for i in range(segments+1):
    t=i/segments;radial=mul(add(mul(n0,math.sin((1-t)*angle)),mul(n1,math.sin(t*angle))),sign*radius/math.sin(angle));expected=add(center,radial)
    residuals=[]
    for q in points:
     rel=sub(q,p0);axial=dot(rel,direction)
     if -2e-6<=axial<=length+2e-6:residuals.append((norm(sub(sub(rel,mul(direction,axial)),expected)),axial))
    matches=[axial for error,axial in residuals if error<3e-6]
    assert matches and max(matches)-min(matches)>.4*length,(pair,i,'missing both distinct endpoint sections',matches)
    errors.append(min((error for error,_ in residuals),default=float('inf')))
   error=max(errors);assert error<3e-6,(backend,variant,pair,error,errors)
   max_arc=max(max_arc,error);edge_rows.append(dict(source_edge=list(pair),signed_side=sign,angle=angle,inferred_radius=radius,stations=segments+1,max_radial_error=error))
  # Retained faces must remain planar and their UV1 must still equal the authored
  # affine field at every retained/inserted corner. No generated strip UV claim.
  shift=min(map(int,m['faces']))-min(map(int,s['faces']));retained=0;corners=0
  for old,f in s['faces'].items():
   key=str(int(old)+shift);assert key in m['faces'];r=m['faces'][key];normal=face_normal(s,f);origin=s['vertices'][str(f['vertices'][0])]
   for i,v in enumerate(r['vertices']):
    q=m['vertices'][str(v)];assert abs(dot(sub(q,origin),normal))<3e-6
    uv=[dot(q,[1,.17,.21]),dot(q,[.11,1,.31])];error=max(abs(x-y) for x,y in zip(uv,m['game_attributes']['uv1'][key][i]));max_uv=max(max_uv,error);assert error<3e-6
    corners+=1
   retained+=1
  provenance=json.loads((D/f'rounded-provenance-{backend}-{variant}.json').read_text())
  bevel_ids={str(v['id']) for v in provenance['output_roles']['housing_finish.bevel_faces']['entities']}
  parents={str(int(fid)+shift):(f,s['game_attributes']['colors'][fid]) for fid,f in s['faces'].items()}
  for fid,f in m['faces'].items():
   if fid in parents:
    old,colors=parents[fid];assert all(c==colors[0] for c in colors)
    assert all(c==colors[0] for c in m['game_attributes']['colors'][fid])
    # Recover each source UV0's affine field from independent plane coordinates.
    original=[s['vertices'][str(v)] for v in old['vertices']];a0=original[0]
    j,k=next((j,k) for j in range(1,len(original)) for k in range(j+1,len(original)) if norm(cross(sub(original[j],a0),sub(original[k],a0)))>1e-7)
    u,v=sub(original[j],a0),sub(original[k],a0);uu,vv,uv=dot(u,u),dot(v,v),dot(u,v);det=uu*vv-uv*uv
    for q,actual in zip([m['vertices'][str(v)] for v in f['vertices']],f['corner_uvs']):
     rel=sub(q,a0);du,dv=dot(rel,u),dot(rel,v);alpha,beta=(du*vv-dv*uv)/det,(dv*uu-du*uv)/det
     expected=[old['corner_uvs'][0][h]+alpha*(old['corner_uvs'][j][h]-old['corner_uvs'][0][h])+beta*(old['corner_uvs'][k][h]-old['corner_uvs'][0][h]) for h in range(2)]
     error=max(abs(x-y) for x,y in zip(actual,expected));max_uv0=max(max_uv0,error);assert error<3e-6
   else:
    ancestors=provenance['face_ancestry'][fid];assert ancestors
    source=min(ancestors);old,colors=parents[str(source)]
    assert f['material']==old['material']
    assert f.get('shading','flat')==('smooth' if fid in bevel_ids else old.get('shading','flat'))
    assert m['game_attributes']['uv1'][fid]==f['corner_uvs']
    expected=[sum(c[h] for c in colors)/len(colors) for h in range(4)]
    assert all(max(abs(x-y) for x,y in zip(c,expected))<1e-7 for c in m['game_attributes']['colors'][fid])
    generated_patches+=1
  # Independent dimensional expectations from the literal outline and parameters.
  scale=values['housing_scale'];bounds={k:[fn(q[i] for q in points) for i in range(3)] for k,fn in [('min',min),('max',max)]}
  assert abs(bounds['min'][0]+3*scale)<3e-6 and abs(bounds['max'][0]-3*scale)<3e-6
  assert abs(bounds['min'][1]+2*scale)<3e-6 and abs(bounds['max'][1]-2*scale)<3e-6
  assert any(all(abs(m['vertices'][str(v)][2])<3e-6 for v in f['vertices']) for f in m['faces'].values())
  assert any(all(abs(m['vertices'][str(v)][2]-values['housing_depth'])<3e-6 for v in f['vertices']) for f in m['faces'].values())
  sv,rv=volume(s),volume(m);assert 0<rv<sv
  final=json.loads((D/f'assembly-{backend}-{variant}.json').read_text())
  shell=final['parts']['housing_mesh']['mesh'];cover=final['parts']['cover_mesh']['mesh']
  supporting=[];original_points=list(s['vertices'].values())
  for source_face in s['faces'].values():
   normal=face_normal(s,source_face);origin=s['vertices'][str(source_face['vertices'][0])]
   if max(dot(sub(q,origin),normal) for q in original_points)<3e-6:supporting.append((origin,normal))
  assert len(supporting)>=6
  for represented in [m,shell]:
   error=max(dot(sub(q,origin),normal) for q in represented['vertices'].values() for origin,normal in supporting)
   max_envelope_error=max(max_envelope_error,error);assert error<3e-6,(backend,variant,'supporting plane overshoot',error)

  floor=values['housing_depth']-.55
  cap=next(f for f in m['faces'].values() if all(abs(m['vertices'][str(v)][2]-values['housing_depth'])<3e-6 for v in f['vertices']) and face_normal(m,f)[2]>.999)
  source_ring=[m['vertices'][str(v)][:2] for v in cap['vertices']]
  expected_floor=[]
  for i,q in enumerate(source_ring):
   prev,nxt=source_ring[i-1],source_ring[(i+1)%len(source_ring)]
   u,v=sub(q,prev),sub(nxt,q);nu,nv=unit([-u[1],u[0]]),unit([-v[1],v[0]])
   det=nu[0]*nv[1]-nu[1]*nv[0]
   if abs(det)<1e-8:offset=mul(nu,.0625)
   else:offset=[.0625*(nv[1]-nu[1])/det,.0625*(nu[0]-nv[0])/det]
   expected_floor.append(add(q,offset)+[floor])
  floor_face=next(f for f in shell['faces'].values() if all(abs(shell['vertices'][str(v)][2]-floor)<3e-6 for v in f['vertices']) and face_normal(shell,f)[2]>.999)
  floor_points=[shell['vertices'][str(v)] for v in floor_face['vertices']]
  assert len(floor_points)==len(expected_floor)
  floor_error=max(min(math.dist(q,r) for r in floor_points) for q in expected_floor);assert floor_error<3e-6
  instances={i['name']:i['frame'] for i in final['instances']};identity=[[1,0,0],[0,1,0],[0,0,1]]
  assert instances['housing']==dict(translation=[0,0,0],rotation=identity)
  frame=instances['cover'];assert frame['rotation']==identity and max(abs(x-y) for x,y in zip(frame['translation'],[0,0,values['housing_depth']-.1]))<3e-6
  cover_points=[add(frame['translation'],[dot(row,q) for row in frame['rotation']]) for q in cover['vertices'].values()]
  cavity=[q[:2] for q in floor_points]
  def point_segment(p,a,b):
   d=sub(b,a);t=max(0,min(1,dot(sub(p,a),d)/dot(d,d)));return math.dist(p,add(a,mul(d,t)))
  def inside(p):
   return sum(1 for a,b in zip(cavity,cavity[1:]+cavity[:1]) if (a[1]>p[1])!=(b[1]>p[1]) and p[0]<(b[0]-a[0])*(p[1]-a[1])/(b[1]-a[1])+a[0])%2==1
  assert all(inside(q[:2]) for q in cover_points)
  # Cover's actual axis-aligned outer rectangle must clear every cavity edge.
  low=[min(q[k] for q in cover_points) for k in range(3)];high=[max(q[k] for q in cover_points) for k in range(3)]
  rectangle=[[low[0],low[1]],[high[0],low[1]],[high[0],high[1]],[low[0],high[1]]]
  def orient(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
  lateral_clearance=float('inf')
  for a,b in zip(rectangle,rectangle[1:]+rectangle[:1]):
   for c,d in zip(cavity,cavity[1:]+cavity[:1]):
    assert not (orient(a,b,c)*orient(a,b,d)<0 and orient(c,d,a)*orient(c,d,b)<0)
    lateral_clearance=min(lateral_clearance,point_segment(a,c,d),point_segment(b,c,d),point_segment(c,a,b),point_segment(d,a,b))
  assert lateral_clearance>.1
  cover_bottom=low[2];assert cover_bottom-floor>.44999
  supports=final['parts']['support_mesh']['mesh'];support_contacts=[]
  insert_bottom=next(f for f in cover['faces'].values() if len(f.get('hole_names',[]))==3 and all(abs(cover['vertices'][str(v)][2])<3e-6 for v in f['vertices']))
  opening_x=max(abs(cover['vertices'][str(v)][0]) for v in insert_bottom['vertices'][insert_bottom['hole_starts'][0]:])
  assert opening_x<1.35
  for i,(x,y) in enumerate([(-1.65,-1.05),(-1.65,1.05),(1.65,-1.05),(1.65,1.05)]):
   support_frame=instances['support_'+str(i)]
   assert support_frame['rotation']==identity and max(abs(a-b) for a,b in zip(support_frame['translation'],[x,y,values['housing_depth']-.325]))<3e-6
   points=[add(support_frame['translation'],[dot(row,q) for row in support_frame['rotation']]) for q in supports['vertices'].values()]
   bottom=min(q[2] for q in points);top=max(q[2] for q in points)
   assert abs(bottom-floor)<3e-6 and abs(top-cover_bottom)<3e-6
   assert all(inside(q[:2]) for q in points)
   assert all(low[0]<q[0]<high[0] and low[1]<q[1]<high[1] for q in points)
   # Verify against actual imported-side mouth geometry, avoiding every hole.
   assert all(abs(q[0])>opening_x+.1 for q in points)
   support_contacts.append(dict(instance='support_'+str(i),floor_contact_error=abs(bottom-floor),insert_contact_error=abs(top-cover_bottom)))
  floor_area=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(cavity,cavity[1:]+cavity[:1]))/2
  expected_shell_volume=rv-floor_area*.55;shell_volume=volume(shell)
  cavity_volume_error=abs(shell_volume-expected_shell_volume);assert shell_volume>0 and cavity_volume_error<3e-5
  rows.append(dict(cavity_floor=floor,support_contacts=support_contacts,cavity_offset_error=floor_error,cavity_volume_error=cavity_volume_error,final_shell_volume=shell_volume,actual_assembly_frames_checked=True,lateral_cover_clearance=lateral_clearance,cover_floor_clearance=cover_bottom-floor,backend=backend,variant=variant,source_edges=len(edge_rows),circular_stations=len(edge_rows)*(segments+1),edge_checks=edge_rows,retained_faces=retained,retained_uv1_corners=corners,bounds=bounds,junction_z_overshoot=max(-bounds['min'][2],bounds['max'][2]-values['housing_depth']),source_volume=sv,rounded_volume=rv))
report=dict(status='pass',variants=rows,max_cylindrical_station_error=max_arc,max_retained_affine_uv1_error=max_uv,max_retained_affine_uv0_error=max_uv0,max_supporting_plane_overshoot=max_envelope_error,generated_patches_attribute_checked=generated_patches,scope='Independent signed source-plane circular stations at both strip ends, source supporting-plane envelope, retained affine UV0/UV1 and colors, generated-channel policy via declared ancestry, cavity offset/volume, actual frames and support/insert contact. Junctions are sampled radial patches; no rolling-ball, tangent-continuity, analytic corner-volume, or atlas claim.')
(D/'independent-geometry-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
