#!/usr/bin/env python3
"""Independently check GLB corner channels against resolved source mesh corners."""
import argparse,collections,hashlib,json,math,struct
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory
raw=(D/'housing.glb').read_bytes();n=struct.unpack_from('<I',raw,12)[0];g=json.loads(raw[20:20+n]);data=raw[28+n:];assembly=json.loads((D/'assembly-output.json').read_text())
def f32(v):return struct.unpack('<f',struct.pack('<f',v))[0]
def values(i):
 a=g['accessors'][i];v=g['bufferViews'][a['bufferView']];dims={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[a['type']];assert a['componentType']==5126;start=v.get('byteOffset',0)+a.get('byteOffset',0);stride=v.get('byteStride',4*dims);return [struct.unpack_from('<'+'f'*dims,data,start+k*stride) for k in range(a['count'])]
def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def cross(a,b):return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def triangle_area(a,b,c):return tuple(x*.5 for x in cross(sub(b,a),sub(c,a)))
def boundary_area(source,face):
 # Each ring keeps its source winding, so clockwise holes subtract. Local
 # displacements avoid cancellation from a translated part's coordinates.
 starts=[0]+face.get('hole_starts',[])+[len(face['vertices'])];result=[0.,0.,0.]
 for lo,hi in zip(starts,starts[1:]):
  ring=[tuple(map(f32,source['vertices'][str(v)])) for v in face['vertices'][lo:hi]]
  for a,b in zip(ring,ring[1:]+ring[:1]):
   area=triangle_area(ring[0],a,b);result=[x+y for x,y in zip(result,area)]
 return tuple(result)
# At each original source corner, position, material and all corner channels must
# stay associated. This works for arbitrary polygon triangulation and named holes.
count=0;rows=[];max_area_vector_error=0.;max_normal_error=0.
for m in g['meshes']:
 name=m['name'];assert name in assembly['parts'],(name,assembly['parts'].keys());source=assembly['parts'][name]['mesh'];known=set();owners=collections.defaultdict(set)
 normal_triangles=[];expected_areas={ident:boundary_area(source,face) for ident,face in source['faces'].items()};exported_areas={ident:[0.,0.,0.] for ident in source['faces']};face_triangle_counts=collections.Counter()
 for ident,face in source['faces'].items():
  for i,vert in enumerate(face['vertices']):
   record=(face['material'],tuple(map(f32,source['vertices'][str(vert)])),tuple(map(f32,face['corner_uvs'][i])),tuple(map(f32,source['game_attributes']['uv1'][ident][i])),tuple(map(f32,source['game_attributes']['colors'][ident][i])))
   known.add(record);owners[record].add(ident)
 triangles=0;seen=set()
 for prim in m['primitives']:
  attrs=prim['attributes'];assert {'POSITION','NORMAL','TANGENT','TEXCOORD_0','TEXCOORD_1','COLOR_0'}<=attrs.keys();channels={k:values(v) for k,v in attrs.items()};num=len(channels['POSITION']);assert all(len(v)==num for v in channels.values());assert num%3==0
  material=int(g['materials'][prim['material']]['name'].split('_')[-1])
  records=[]
  for i in range(num):
   record=(material,channels['POSITION'][i],channels['TEXCOORD_0'][i],channels['TEXCOORD_1'][i],channels['COLOR_0'][i]);assert record in known,(name,record);seen.add(record);records.append(record)
   normal=channels['NORMAL'][i];tangent=channels['TANGENT'][i];assert abs(sum(x*x for x in normal)-1)<2e-5;assert abs(sum(x*x for x in tangent[:3])-1)<2e-5;assert abs(sum(x*y for x,y in zip(normal,tangent)))<2e-5;assert tangent[3] in [-1,1]
  for channel in ['TEXCOORD_0','TEXCOORD_1']:
   for i in range(0,num,3):
    x,y,z=channels[channel][i:i+3];assert abs((y[0]-x[0])*(z[1]-x[1])-(y[1]-x[1])*(z[0]-x[0]))>1e-12,(name,channel,i)
  for i in range(0,num,3):
   common=owners[records[i]]&owners[records[i+1]]&owners[records[i+2]]
   assert len(common)==1,(name,'triangle must belong to one source face',i,sorted(common))
   ident=next(iter(common));area=triangle_area(*channels['POSITION'][i:i+3]);expected_area=expected_areas[ident]
   normal_triangles.append(dict(face=ident,positions=channels['POSITION'][i:i+3],normals=channels['NORMAL'][i:i+3],area=area))
   assert sum(x*y for x,y in zip(area,expected_area))>0.,(name,ident,'collapsed or reversed triangle',i)
   exported_areas[ident]=[x+y for x,y in zip(exported_areas[ident],area)];face_triangle_counts[ident]+=1
  triangles+=num//3;count+=num
 expected=sum(len(f['vertices'])+2*len(f.get('hole_starts',[]))-2 for f in source['faces'].values());assert triangles==expected
 assert known<=seen,(name,'source corner missing from export')
 mesh_area_error=0.
 for ident,expected_area in expected_areas.items():
  assert face_triangle_counts[ident]>0,(name,ident,'source face has no exported triangles')
  error=math.dist(exported_areas[ident],expected_area);tolerance=1e-8+1e-6*math.hypot(*expected_area)
  assert error<=tolerance,(name,ident,'oriented triangle area differs from source boundary',exported_areas[ident],expected_area,error,tolerance)
  mesh_area_error=max(mesh_area_error,error)
 # Rebuild area-weighted split normals independently from actual exported
 # triangles, source shading flags, source vertex positions and crease edges.
 edges=collections.defaultdict(list)
 def edge_key(a,b):return tuple(sorted([tuple(a),tuple(b)]))
 sharp={edge_key(tuple(map(f32,source['vertices'][str(e['vertices'][0])])),tuple(map(f32,source['vertices'][str(e['vertices'][1])]))) for e in source['edges'].values() if e['crease']>0}
 for tid,t in enumerate(normal_triangles):
  for a,b in zip(t['positions'],t['positions'][1:]+t['positions'][:1]):edges[edge_key(a,b)].append(tid)
 adjacent=collections.defaultdict(list)
 for edge,tids in edges.items():
  if len(tids)==2 and edge not in sharp and all(source['faces'][normal_triangles[t]['face']].get('shading','flat')=='smooth' for t in tids):
   x,y=tids;adjacent[x].append((y,edge));adjacent[y].append((x,edge))
 smooth_corners=0;flat_corners=0;normal_error=0.
 for tid,t in enumerate(normal_triangles):
  for q,actual in zip(t['positions'],t['normals']):
   reached={tid};pending=[tid]
   while pending:
    for neighbor,edge in adjacent[pending.pop()]:
     if q in edge and neighbor not in reached:reached.add(neighbor);pending.append(neighbor)
   total=[sum(normal_triangles[j]['area'][k] for j in reached) for k in range(3)];length=math.hypot(*total);assert length>0
   expected=tuple(v/length for v in total);error=math.dist(actual,expected);normal_error=max(normal_error,error)
   assert error<3e-5,(name,tid,q,actual,expected,error)
   if source['faces'][t['face']].get('shading','flat')=='smooth':smooth_corners+=1
   else:flat_corners+=1
 assert flat_corners>0
 if name=='housing_mesh':assert smooth_corners>0
 max_normal_error=max(max_normal_error,normal_error)
 max_area_vector_error=max(max_area_vector_error,mesh_area_error)
 rows.append(dict(mesh=name,triangles=triangles,source_faces=len(expected_areas),max_oriented_area_vector_error=mesh_area_error,smooth_corners=smooth_corners,flat_corners=flat_corners,max_split_normal_error=normal_error))
options=json.loads((Path(__file__).resolve().parent/'export-options.json').read_text())
for material in g['materials']:
 source=options['materials'][material['name'].split('_')[-1]];pbr=material['pbrMetallicRoughness']
 assert max(abs(a-b) for a,b in zip(pbr['baseColorFactor'],source['base_color']))<1e-6
 assert abs(pbr['metallicFactor']-source['metallic'])<1e-6 and abs(pbr['roughnessFactor']-source['roughness'])<1e-6
 assert material.get('doubleSided',False)==source['double_sided']
report=dict(status='pass',glb_sha256=hashlib.sha256(raw).hexdigest(),meshes=rows,corner_records=count,all_exported_position_uv0_uv1_color_tuples_match_source_after_f32=True,all_source_corner_records_present=True,all_triangles_belong_to_one_source_face=True,all_triangles_follow_source_face_winding=True,per_face_oriented_areas_match_source_boundaries_including_holes=True,max_oriented_area_vector_error=max_area_vector_error,pbr_materials_match_options=True,normal_tangent_frames_valid=True,source_shading_split_normals_independently_verified=True,max_split_normal_error=max_normal_error,no_collapsed_uv_triangles=True,scope='source-corner association, source-face triangle ownership/winding, oriented boundary area including holes and triangle counts; no atlas nonoverlap or uniform-density claim')
(D/'independent-export-audit-current.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
