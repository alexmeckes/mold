#!/usr/bin/env python3
"""Independent boundary, volume and assembled-fit checks on both backends."""
import argparse
import json
import math
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
a = p.parse_args()
D = a.directory
F = Path(__file__).resolve().parent
C = json.loads((F/'geometry-contract.json').read_text())
P = json.loads((F/'hatch-program.json').read_text())
rows = []
errors = dict(offset=0., volume=0., height=0.)


def area(ring):
    return sum(x[0]*y[1]-y[0]*x[1] for x,y in zip(ring, ring[1:]+ring[:1]))/2


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def volume(mesh):
    total = 0.
    # Signed boundary integrals; inner rings subtract automatically. No engine
    # triangulator, miter helper, or exported triangle buffers are used here.
    for face in mesh['faces'].values():
        starts = [0]+face.get('hole_starts', [])+[len(face['vertices'])]
        for lo, hi in zip(starts, starts[1:]):
            ring = [mesh['vertices'][str(v)] for v in face['vertices'][lo:hi]]
            for i in range(1, len(ring)-1):
                total += sum(x*y for x,y in zip(ring[0], cross(ring[i], ring[i+1])))/6
    return total


def compare_volume(mesh, expected):
    actual = volume(mesh)
    error = abs(actual-expected)
    errors['volume'] = max(errors['volume'], error)
    assert error < 2e-5, (actual, expected, error)
    assert actual > 0
    return actual


def plane_points(mesh, z):
    points = [v for v in mesh['vertices'].values() if abs(v[2]-z)<2e-6]
    errors['height'] = max(errors['height'], max((abs(v[2]-z) for v in points), default=0.))
    return [v[:2] for v in points]


def classify_ring(points, source, distance):
    # Find the unique corner satisfying the two adjacent original edge-line
    # distance equations. This checks the output directly, without constructing
    # a replacement offset polygon.
    ordered = []
    for i, corner in enumerate(source):
        normals = []
        for start, end in [(source[i-1],corner), (corner,source[(i+1)%len(source)])]:
            dx, dy = end[0]-start[0], end[1]-start[1]
            length = math.hypot(dx,dy)
            normals.append((dy/length,-dx/length))
        def error(q):
            return max(abs((q[0]-corner[0])*nx+(q[1]-corner[1])*ny-distance) for nx,ny in normals)
        candidates = sorted((error(q),q) for q in points)
        assert candidates and candidates[0][0] < 2e-6, (i,distance,candidates[:1])
        assert len(candidates)==1 or candidates[1][0] > 2e-6, 'ambiguous corner match'
        errors['offset'] = max(errors['offset'],candidates[0][0])
        ordered.append(candidates[0][1])
    assert len({tuple(q) for q in ordered})==len(source)
    return ordered


def vecsub(a,b):return [x-y for x,y in zip(a,b)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def normalized(v):return [x/math.sqrt(dot(v,v)) for x in v]
def newell(mesh,face):
 p=[mesh['vertices'][str(i)] for i in face['vertices']];n=[0.,0.,0.]
 for i in range(1,len(p)-1):
  c=cross(vecsub(p[i],p[0]),vecsub(p[i+1],p[0]));n=[x+y for x,y in zip(n,c)]
 return normalized(n)

def bevel_offsets(before,after,box,width,expected_edges):
 # Independently recover selected source edges from the fixture's literal bounds.
 selected={}
 for ident,e in before['edges'].items():
  p=[before['vertices'][str(v)] for v in e['vertices']]
  if all(box[0][k]<=v[k]<=box[1][k] for v in p for k in range(3)):
   selected[tuple(sorted(e['vertices']))]=p
 assert len(selected)==expected_edges,(len(selected),expected_edges)
 degree={}
 for pair in selected:
  for v in pair:degree[v]=degree.get(v,0)+1
 checked=0;corner_checks=0;cutback_checks=0
 for fid,source in before['faces'].items():
  assert fid in after['faces'],'source face identity lost'
  result=after['faces'][fid];normal=newell(before,source)
  original=[before['vertices'][str(v)] for v in source['vertices']]
  chosen=[]
  for a,b in zip(source['vertices'],source['vertices'][1:]+source['vertices'][:1]):
   if tuple(sorted([a,b])) in selected:
    start=before['vertices'][str(a)];end=before['vertices'][str(b)]
    inward=normalized(cross(normal,vecsub(end,start)));chosen.append((start,inward))
  # Each offset corner must satisfy both adjacent source-line equations,
  # including zero distance to an unselected boundary. Check cutbacks separately.
  result_points=[after['vertices'][str(v)] for v in result['vertices']]
  for index,vid in enumerate(source['vertices']):
   if vid not in degree:continue
   prev=source['vertices'][index-1];nxt=source['vertices'][(index+1)%len(source['vertices'])]
   p=before['vertices'][str(vid)];equations=[];directions=[]
   for a,b,other in [(prev,vid,prev),(vid,nxt,nxt)]:
    pa=before['vertices'][str(a)];pb=before['vertices'][str(b)]
    inward=normalized(cross(normal,vecsub(pb,pa)))
    chosen_edge=tuple(sorted([a,b])) in selected
    equations.append((inward,width if chosen_edge else 0.))
    if chosen_edge:directions.append(normalized(vecsub(before['vertices'][str(other)],p)))
   if not directions:continue
   candidates=[q for q in result_points if max(abs(dot(vecsub(q,p),n)-d) for n,d in equations)<2e-6]
   assert len(candidates)==1,(fid,vid,'ambiguous or missing offset corner',candidates)
   q=candidates[0];corner_checks+=1
   errors['offset']=max(errors['offset'],max(abs(dot(vecsub(q,p),n)-d) for n,d in equations))
   if degree[vid]>=2:
    for direction in directions:
     expected=[q[k]+width*direction[k] for k in range(3)]
     residual=min(math.dist(expected,r) for r in result_points)
     assert residual<2e-6,(fid,vid,'missing strip cutback',residual)
     errors['offset']=max(errors['offset'],residual);cutback_checks+=1
  for v in result['vertices']:
   q=after['vertices'][str(v)]
   assert abs(dot(vecsub(q,original[0]),normal))<2e-6
   if str(v) in before['vertices']:continue
   if chosen:
    residual=min(abs(dot(vecsub(q,p),inward)-width) for p,inward in chosen)
    assert residual<2e-6,(fid,v,residual)
    errors['offset']=max(errors['offset'],residual);checked+=1
   else:
    # Termination points must stay on an original endpoint cap boundary line.
    residual=min(math.sqrt(dot(cross(vecsub(q,a),vecsub(b,a)),cross(vecsub(q,a),vecsub(b,a)))/dot(vecsub(b,a),vecsub(b,a))) for a,b in zip(original,original[1:]+original[:1]))
    assert residual<2e-6,(fid,v,residual)
    errors['offset']=max(errors['offset'],residual)
 assert checked>0
 return dict(selected_edges=len(selected),degree_counts={str(d):sum(v==d for v in degree.values()) for d in [1,2,3]},checked_offset_corners=checked,dual_equation_corners=corner_checks,strip_cutbacks=cutback_checks,signed_volume=volume(after))

for backend in ['gpu','reference']:
 for variant in ['default','resized']:
  resolved=json.loads((D/f'assembly-{backend}-{variant}.json').read_text())
  baseline=json.loads((D/('baseline-assembly.json' if variant=='default' else 'baseline-resized-assembly.json')).read_text())
  meshes={k:v['mesh'] for k,v in resolved['parts'].items()};sources={k:v['mesh'] for k,v in baseline['parts'].items()}
  # Replay allocates fresh IDs. All blanks precede finishing, so their allocation
  # sequence has one uniform shift, derived from the first retained frame face.
  # Geometry checks below independently verify the resulting correspondence.
  shift=min(map(int,meshes['frame_mesh']['faces']))-min(map(int,sources['frame_mesh']['faces']))
  def shifted(mesh):
   mesh=json.loads(json.dumps(mesh))
   for table in ['vertices','faces','edges']:
    mesh[table]={str(int(k)+shift):v for k,v in mesh[table].items()}
   for face in mesh['faces'].values():face['vertices']=[v+shift for v in face['vertices']]
   for edge in mesh['edges'].values():edge['vertices']=[v+shift for v in edge['vertices']]
   for channel,values in mesh['game_attributes'].items():
    if isinstance(values,dict):mesh['game_attributes'][channel]={str(int(k)+shift):v for k,v in values.items()}
   return mesh
  sources={k:shifted(v) for k,v in sources.items()}
  values={k:v['value'] for k,v in P['parameters'].items()}
  if variant=='resized':values.update(C['changed_parameters'])
  frame_check=bevel_offsets(sources['frame_mesh'],meshes['frame_mesh'],[[-2.3,-2.3,-.001],[3.4,2.3,.7]],values['bevel_width'],16)
  crossbar_check=bevel_offsets(sources['crossbar_mesh'],meshes['crossbar_mesh'],[[-2.3,-.26,.49],[-1.7,.26,.7]],values['bevel_width'],2)
  assert frame_check['degree_counts']['3']>0 and frame_check['degree_counts']['2']>0
  assert crossbar_check['degree_counts']['1']==2
  cover=meshes['cover_mesh'];source=sources['cover_mesh'];depth=values['cover_depth']
  cap=next(f for f in source['faces'].values() if len(f.get('hole_names',[]))==2 and all(abs(source['vertices'][str(v)][2])<2e-6 for v in f['vertices']))
  starts=[0]+cap['hole_starts']+[len(cap['vertices'])]
  loops=[[source['vertices'][str(v)][:2] for v in cap['vertices'][lo:hi]] for lo,hi in zip(starts,starts[1:])]
  holes=dict(zip(cap['hole_names'],loops[1:]));removed=0.;rings=0
  for i,cx in enumerate([-.75,.75]):
   ring=holes['vent_'+str(i)]
   if area(ring)<0:ring=list(reversed(ring))
   points=[p for p in cover['vertices'].values() if abs(p[0]-cx)<.65 and abs(p[1])<.3]
   for side,width,segments in [('front',values['front_rim'],3),('back',values['back_rim'],2)]:
    bands=[]
    for step in range(segments+1):
     angle=step*math.pi/(2*segments);travel=width*(1-math.cos(angle));z=depth-travel if side=='front' else travel
     candidates=[p[:2] for p in points if abs(p[2]-z)<2e-6]
     assert len(candidates)==len(ring),(side,step,len(candidates),len(ring))
     result=classify_ring(candidates,ring,width*(1-math.sin(angle)));bands.append((z,result));rings+=1
    for (za,ra),(zb,rb) in zip(bands,bands[1:]):
     midpoint=[[(x+y)/2 for x,y in zip(a,b)] for a,b in zip(ra,rb)]
     removed+=abs(za-zb)*(area(ra)+4*area(midpoint)+area(rb)-6*area(ring))/6
  expected=(abs(area(loops[0]))-sum(abs(area(v)) for v in loops[1:]))*depth-removed
  cover_volume=compare_volume(cover,expected)
  preserved_midpoints=0
  for vid,p in source['vertices'].items():
   if abs(p[2]-depth*.5)<2e-6:
    assert cover['vertices'][vid]==p;preserved_midpoints+=1
  assert preserved_midpoints>0
  consumed_cut_vertices=[vid for vid,p in source['vertices'].items() if 2e-6<p[2]<values['back_rim']-2e-6]
  assert len(consumed_cut_vertices)==20,('expected one complete near-back cut per vent',len(consumed_cut_vertices))
  assert all(vid not in cover['vertices'] for vid in consumed_cut_vertices)
  consumed_band_faces=[fid for fid,f in source['faces'].items() if all(source['vertices'][str(v)][2]<values['back_rim']-2e-6 for v in f['vertices']) and any(source['vertices'][str(v)][2]>2e-6 for v in f['vertices'])]
  assert len(consumed_band_faces)==20
  assert all(fid not in cover['faces'] for fid in consumed_band_faces)
  channel_error=0.
  for fid,f in cover['faces'].items():
   if fid not in source['faces']:continue
   for i,vid in enumerate(f['vertices']):
    p=cover['vertices'][str(vid)];authoring=[p[0]+5.5,p[1],p[2]]
    uv=[dot(authoring,[1,.17,.21]),dot(authoring,[.11,1,.31])]
    channel_error=max(channel_error,max(abs(x-y) for x,y in zip(uv,cover['game_attributes']['uv1'][fid][i])))
  assert channel_error<2e-6,channel_error
  rows.append(dict(backend=backend,variant=variant,frame=frame_check,crossbar=crossbar_check,cover_volume=cover_volume,rim_removed_volume=removed,rim_rings_checked=rings,preserved_wall_cut_vertices=preserved_midpoints,consumed_cut_vertices=len(consumed_cut_vertices),consumed_band_faces=len(consumed_band_faces),retained_cover_uv1_error=channel_error))
report=dict(status='pass',variants=rows,max_errors=errors,scope='Independent source-edge offsets, endpoint cap boundaries, represented cover volume, both rim profiles, preserved middle wall cuts and retained affine UV1. No rolling-ball or solid-containment claim.')
(D/'independent-geometry-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
