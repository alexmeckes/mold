import json,gzip,sys,hashlib,math
from pathlib import Path
sys.path.insert(0,'scripts')
from surface_topology_transition_oracles import bounded_source_references
out=Path(__file__).resolve().parent
source_path=Path('artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz')
source=json.load(gzip.open(source_path,'rt'));references=bounded_source_references(source)
# Verify the full frozen reference is exactly an extruded piecewise-affine x/z curve.
xs=sorted({p[0] for p in source['vertices'].values()});ys=sorted({p[1] for p in source['vertices'].values()})
assert xs==list(range(-8,9)) and ys==list(range(-8,17))
assert len(source['vertices'])==len(xs)*len(ys)
for p in source['vertices'].values():assert p[2]==p[0]*p[0]/128
for f in source['faces'].values():
 ps=[source['vertices'][str(v)] for v in f['vertices']];xx={p[0] for p in ps};yy={p[1] for p in ps};assert len(ps)==4 and len(xx)==len(yy)==2 and max(xx)-min(xx)==max(yy)-min(yy)==1
 assert {(p[0],p[1]) for p in ps}=={(x,y) for x in xx for y in yy}
records={}
for operation,reference in references.items():
 mesh=reference['mesh'];selected=set(map(str,reference['faces']));assert selected==set(mesh['faces']) and len(selected)==len(reference['faces'])
 assert reference['max_distance']==.25 and mesh['next_id']==source['next_id']
 vertices={str(v) for f in mesh['faces'].values() for v in f['vertices']};assert vertices==set(mesh['vertices'])
 pairs={tuple(sorted(map(str,(a,b)))) for f in mesh['faces'].values() for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
 actual_pairs=[tuple(sorted(map(str,e['vertices']))) for e in mesh['edges'].values()];assert set(actual_pairs)==pairs and len(actual_pairs)==len(pairs)
 for field in ('faces','vertices','edges'):
  for key,value in mesh[field].items():assert source[field][key]==value,(operation,field,key)
 for channel,values in source.get('game_attributes',{}).items():
  assert channel in ('colors','uv1');assert mesh['game_attributes'][channel]=={f:value for f,value in values.items() if f in selected}
 assert set(mesh['game_attributes'])==set(source['game_attributes'])
 xmin=min(p[0] for p in mesh['vertices'].values());xmax=max(p[0] for p in mesh['vertices'].values());ymin=min(p[1] for p in mesh['vertices'].values());ymax=max(p[1] for p in mesh['vertices'].values())
 rectangle={f for f,face in source['faces'].items() if all(xmin<=source['vertices'][str(v)][0]<=xmax and ymin<=source['vertices'][str(v)][1]<=ymax for v in face['vertices'])}
 assert rectangle==selected
 records[operation]=dict(faces=len(selected),vertices=len(vertices),edges=len(pairs),bounds=dict(x=[xmin,xmax],y=[ymin,ymax]),exact_original_ids_records_corner_fields_edge_policies_and_next_id=True,indexed_closure_exact=True,full_rectangular_product_no_missing_cells=True)
# Inspect the actual original selected source regions and independently audited hard guides.
cage_path=Path('artifacts/authored-path-finishing/workflow/reference/cage/authoring.native.json.gz');content=json.load(gzip.open(cage_path,'rt'))['payload']['content'];cage=content['mesh']
pole_ids=[str(e['id']) for e in content['outputs']['border.interior_fill']['entities']];pole_points=[cage['vertices'][str(v)] for f in pole_ids for v in cage['faces'][f]['vertices']]
assert all(-4<=p[1]<=4 for p in pole_points)
# Rails in the upper replacement are the collar's outer boundary and the count-checked sheet rim.
def face_edges(ids):
 pairs={}
 for f in ids:
  vs=cage['faces'][str(f)]['vertices']
  for a,b in zip(vs,vs[1:]+vs[:1]):key=tuple(sorted((a,b)));pairs[key]=pairs.get(key,0)+1
 return pairs
collar=[e['id'] for e in content['outputs']['cage.shoulder_collar']['entities']];walls=[e['id'] for e in content['outputs']['cage.walls']['entities']]
first={pair for pair,count in face_edges(collar).items() if count==1}-set(face_edges(walls));assert len(first)==36
second=set()
for edge in cage['edges'].values():
 a,b=[cage['vertices'][str(v)] for v in edge['vertices']]
 on_rail=lambda p: (-8<=p[0]<=8 and 8<=p[1]<=16)
 if on_rail(a) and on_rail(b) and ((a[0]==b[0] and abs(a[0])==8) or (a[1]==b[1] and a[1] in (8,16))):second.add(tuple(sorted(edge['vertices'])))
assert len(second)==48
rail_points=[cage['vertices'][str(v)] for pair in first|second for v in pair];assert all(8<=p[1]<=16 for p in rail_points)
chosen=json.load(open('artifacts/local/surface-topology-tangent-search-1/chosen-extent-half.json'))
bounds_min=(-16,-1,-10);bounds_max=(-3.5,7,10);tangent_ids=[]
for e in content['outputs']['border.shoulder_transition']['entities']:
 f=str(e['id']);points=[cage['vertices'][str(v)] for v in cage['faces'][f]['vertices']]
 if all(all(bounds_min[k]<=p[k]<=bounds_max[k] for k in range(3)) for p in points):tangent_ids.append(f)
assert len(tangent_ids)==33
local=face_edges(tangent_ids);boundary={str(v) for pair,count in local.items() if count==1 for v in pair};boundary_points=[cage['vertices'][v] for v in boundary]
x_cut=-3.5;z_cut=.09765625
assert all(p[0]<=x_cut and p[2]>=z_cut and -1<=p[1]<=7 for p in boundary_points)
final=json.load(open('artifacts/local/surface-topology-tangent-search-7/result.mesh.json'));audit=json.load(open('artifacts/local/surface-topology-tangent-independent-1/report.json'))
guide_endpoints=[]
for measurement in audit['guides']['measurements']:
 p=cage['vertices'][str(measurement['boundary_vertex'])];actual=final['vertices'][str(measurement['guide_vertex'])];direction=[(actual[k]-p[k])/.5 for k in range(3)]
 for extent in (.25,.75):
  point=[p[k]+extent*direction[k] for k in range(3)];assert point[0]<x_cut-1e-6 and point[2]>z_cut+1e-6 and -1+1e-6<point[1]<7-1e-6
  guide_endpoints.append(point)
report=dict(status='structural_and_geometric_scope_review_passed_pending_complete_cage_and_native_save_checks',scope='recipe-specific immutable input compaction; no kernel optimization or geometry/precision/resource-bound change',references=records,projection_reasoning=dict(frozen_reference='Cartesian product of the exact piecewise-affine even curve z(x) and source y interval',pole='All fixed boundary y coordinates lie in [-4,4]. Convex graph averaging and nearest projection preserve y; lower source includes this range and all nearest triangles.',shoulder='Both retained rails have y in [8,16]. Spacing and bounded pole bias are convex interpolation. Nearest projection on the extruded curve preserves y, so upper source retains geometric nearest points.',tangent='All boundary and authored guide targets satisfy x<=-3.5 and z>=0.09765625. On the negative decreasing source curve, (-3.5,0.09765625) dominates any candidate with greater x; positive-x candidates have a closer negative-x mirror. Thus nearest projection preserves this convex quadrant. Graph averaging preserves it too. Retained x[-8,-3], y[-2,8] contains every relevant nearest point.',tangent_guide_extent_range_checked=[.25,.75],tangent_source_boundary_y=[min(p[1] for p in boundary_points),max(p[1] for p in boundary_points)],geometric_nearest_point_intent_preserved=True),remaining_checks=['Shoulder y=8 is a shared reference feature: deleting the lower incident face may change canonical hit identity, though geometric nearest position is unchanged. Require bit-exact complete baseline and changed cages against workflow-2 before acceptance.','Require unchanged revision-1 and revision-2 native save/load bounds; no history or checksum bypass.','These subsets are specific to this frozen recipe and checked control ranges; do not reuse them as an unrestricted projection target for unrelated authored geometry.'],inputs={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [source_path,cage_path,Path('scripts/surface_topology_transition_oracles.py')]})
(out/'report.json').write_text(json.dumps(report,indent=2));print(json.dumps(report,indent=2))
