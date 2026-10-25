import json,gzip,math,sys,hashlib
from pathlib import Path
sys.path.insert(0,'scripts')
from surface_topology_transition_oracles import measured_boundary_angles,pole_distribution
root=Path(__file__).resolve().parent
source_path=Path('artifacts/authored-path-finishing/workflow/reference/cage/authoring.native.json.gz')
old=json.load(gzip.open(source_path,'rt'))['payload']['content']['mesh']
new_path=Path('artifacts/local/surface-topology-tangent-search-7/result.mesh.json');new=json.load(open(new_path))
records=json.load(open('artifacts/local/surface-topology-tangent-search-7/protocol.json'))
prepared=next(x['response']['result'] for x in records if x['request']['command']=='prepare')
outputs=prepared['outputs'];chosen=json.load(open('artifacts/local/surface-topology-tangent-search-1/chosen-extent-half.json'));params=chosen['params'];selected=set(map(str,chosen['candidate']['faces']));replacement=[str(e['id']) for e in outputs['pole.patch']['entities']]
def sub(a,b):return [x-y for x,y in zip(a,b)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def length(v):return math.sqrt(dot(v,v))
def unit(v):return [x/length(v) for x in v]
def angle(a,b):return math.acos(max(-1,min(1,dot(unit(a),unit(b)))))
def triangles(mesh,face):
 vs=list(map(str,face['vertices']));assert len(vs)==4
 splits=[(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
 return [[mesh['vertices'][vs[i]] for i in split] for split in splits]
def incidence(mesh,faces):
 edges={}
 for f in faces:
  v=list(map(str,mesh['faces'][f]['vertices']))
  for a,b in zip(v,v[1:]+v[:1]):edges.setdefault(tuple(sorted((a,b))),[]).append((f,a,b))
 return edges
uses=incidence(old,old['faces']);local=incidence(old,selected)
boundary_edges={p:v[0] for p,v in local.items() if len(v)==1};internal_edges={p for p,v in local.items() if len(v)==2};nxt={v[1]:v[2] for v in boundary_edges.values()}
anchor=params['base']['boundary_anchor'];start=min(nxt,key=lambda v:length(sub(old['vertices'][v],anchor)));boundary=[];v=start
while v not in boundary:boundary.append(v);v=nxt[v]
assert len(boundary)==24 and v==start
vertices={str(v) for f in selected for v in old['faces'][f]['vertices']};retired_vertices=vertices-set(boundary)
# Compare every serialized geometry/attribute field outside the replaced disk.
outside_faces=set(old['faces'])-selected
for f in outside_faces:assert old['faces'][f]==new['faces'][f],f
for v in set(old['vertices'])-retired_vertices:assert old['vertices'][v]==new['vertices'][v],v
outside_edge_ids=[]
for eid,edge in old['edges'].items():
 pair=tuple(sorted(map(str,edge['vertices'])))
 if pair not in internal_edges:assert new['edges'][eid]==edge,eid;outside_edge_ids.append(eid)
channels={}
for channel,values in old['game_attributes'].items():
 assert channel in ('uv1','colors'),channel
 checked=0
 for f in outside_faces:
  assert values.get(f)==new['game_attributes'].get(channel,{}).get(f),(channel,f)
  checked+=f in values
 channels[channel]=checked
assert set(old['game_attributes'])==set(new['game_attributes'])
for v in boundary:assert old['vertices'][v]==new['vertices'][v]
# Reconstruct original source-owner normals independently from represented triangles.
def edge_normal(owner,pair):
 face=old['faces'][owner];vs=list(map(str,face['vertices']));splits=[(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
 t=next(t for t in splits if set(pair)<={vs[i] for i in t});a,b,c=[old['vertices'][vs[i]] for i in t]
 return unit(cross(sub(b,a),sub(c,a)))
owners={}
for pair in boundary_edges:
 external=[f for f,_,_ in uses[pair] if f not in selected]
 assert len(external)<=1
 owners[pair]=external[0] if external else next(f for f,_,_ in uses[pair] if f in selected)
expected={};guides=[]
for index,incoming in enumerate(params['incoming']):
 station=incoming['boundary_station'];v=boundary[station];incident=[edge_normal(owner,pair) for pair,owner in owners.items() if v in pair];assert len(incident)==2
 n=unit([sum(p[k] for p in incident) for k in range(3)]);d=unit(incoming['direction']);t=unit([d[k]-n[k]*dot(d,n) for k in range(3)]);extent=params['blend_extent'];target=[old['vertices'][v][k]+extent*t[k] for k in range(3)]
 gid=str(outputs[f'pole.vertices.guide_{index}']['entities'][0]['id']);actual=new['vertices'][gid];expected[gid]=target;delta=sub(actual,old['vertices'][v]);error=sub(actual,target)
 guides.append(dict(index=index,boundary_station=station,boundary_vertex=v,guide_vertex=gid,authored_extent=extent,represented_extent=length(delta),extent_error=abs(length(delta)-extent),direction_error_radians=angle(delta,t),maximum_coordinate_error=max(map(abs,error)),position_error=length(error),authored_section_source_normal_angle_radians=min(angle(cross(incoming['cross_section'],incoming['direction']),n),angle(cross(incoming['cross_section'],incoming['direction']),[-x for x in n]))))
feature=math.inf
for f in replacement:
 face=new['faces'][f];vs=list(map(str,face['vertices']));points=[expected.get(v,new['vertices'][v]) for v in vs];splits=[(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
 for i in range(4):feature=min(feature,length(sub(points[i],points[(i+1)%4])))
 for tri in splits:
  p=[points[i] for i in tri];area=length(cross(sub(p[1],p[0]),sub(p[2],p[0])))
  for i in range(3):feature=min(feature,area/length(sub(p[i],p[(i+1)%3])))
precision_bound=feature*2e-6
for g in guides:assert g['maximum_coordinate_error']<=precision_bound,g
# Frozen represented source is piecewise affine in x between integer grid stations.
def target_height(x):
 a=math.floor(x);u=x-a;return ((1-u)*a*a+u*(a+1)**2)/128

def deviation_witnesses(mesh,face_ids):
 errors=[]
 for f in face_ids:
  for t in triangles(mesh,mesh['faces'][f]):
   points=list(t)+[[sum(v[k] for v in t)/3 for k in range(3)]]
   for a,b in zip(t,t[1:]+t[:1]):
    points.append([(a[k]+b[k])/2 for k in range(3)])
    if a[0]!=b[0]:
     for knot in range(math.ceil(min(a[0],b[0])),math.floor(max(a[0],b[0]))+1):
      u=(knot-a[0])/(b[0]-a[0]);points.append([a[k]+u*(b[k]-a[k]) for k in range(3)])
   errors.extend(p[2]-target_height(p[0]) for p in points)
 return dict(samples=len(errors),rms_height_error=math.sqrt(sum(e*e for e in errors)/len(errors)),worst_absolute_height_error=max(map(abs,errors)),method='represented triangle vertices, centroids, edge midpoints and all integer-x frozen-source knot crossings; finite floating-point witnesses')
def height_at(mesh,face_ids,x,y):
 hits=[]
 for f in face_ids:
  for a,b,c in triangles(mesh,mesh['faces'][f]):
   det=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
   if abs(det)<1e-14:continue
   u=((b[1]-c[1])*(x-c[0])+(c[0]-b[0])*(y-c[1]))/det;v=((c[1]-a[1])*(x-c[0])+(a[0]-c[0])*(y-c[1]))/det;w=1-u-v
   if min(u,v,w)>=-1e-9:hits.append(u*a[2]+v*b[2]+w*c[2])
 assert hits,(x,y)
 assert max(hits)-min(hits)<1e-6,(x,y,hits)
 return sum(hits)/len(hits)
grid=[]
for j in range(17):
 for i in range(17):
  x=-7.5+2*i/16;y=3+2*j/16;target=target_height(x);grid.append(dict(x=x,y=y,target=target,before=height_at(old,selected,x,y),after=height_at(new,replacement,x,y)))
def grid_summary(key):
 e=[p[key]-p['target'] for p in grid];return dict(samples=len(e),coverage=1.0,rms_height_error=math.sqrt(sum(v*v for v in e)/len(e)),worst_absolute_height_error=max(map(abs,e)))
report=dict(executor='independent Python audit of CPU-reference-produced complete mesh; no GPU assertion',scope=dict(source_faces=len(old['faces']),result_faces=len(new['faces']),selected_source_faces=len(selected),replacement_faces=len(replacement),boundary_vertices=len(boundary)),outside_exactness=dict(faces=len(outside_faces),vertices=len(set(old['vertices'])-retired_vertices),edges=len(outside_edge_ids),face_channels=channels,uv0_material_shading_and_all_face_fields=True,boundary_positions_exact=True,boundary_edge_fields_exact=True),angles=measured_boundary_angles(new,replacement,.25,sheet_source=old),guides=dict(minimum_feature=feature,coordinate_precision_bound=precision_bound,measurements=guides),poles=pole_distribution(new,replacement),frozen_source=dict(reference='retained base grid z=x^2/128 at integer x, linearly interpolated between stations',source_triangle_witnesses=deviation_witnesses(old,selected),result_triangle_witnesses=deviation_witnesses(new,replacement),physical_grid=dict(bounds=dict(x=[-7.5,-5.5],y=[3,5]),dimensions=[17,17],before=grid_summary('before'),after=grid_summary('after'))),inputs={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [source_path,new_path]})
(root/'report.json').write_text(json.dumps(report,indent=2));(root/'physical-grid-samples.json').write_text(json.dumps(grid,indent=2));print(json.dumps(report,indent=2))
