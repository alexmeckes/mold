#!/usr/bin/env python3
"""Independently check GLB corner channels against resolved source mesh corners."""
import argparse,collections,hashlib,json,math,struct
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory
raw=(D/'enclosure.glb').read_bytes();n=struct.unpack_from('<I',raw,12)[0];g=json.loads(raw[20:20+n]);data=raw[28+n:];assembly=json.loads((D/'assembly-output.json').read_text())
def f32(v):return struct.unpack('<f',struct.pack('<f',v))[0]
def values(i):
 a=g['accessors'][i];v=g['bufferViews'][a['bufferView']];dims={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[a['type']];assert a['componentType']==5126;start=v.get('byteOffset',0)+a.get('byteOffset',0);stride=v.get('byteStride',4*dims);return [struct.unpack_from('<'+'f'*dims,data,start+k*stride) for k in range(a['count'])]
# At each original source corner, position, material and all corner channels must
# stay associated. This works for arbitrary polygon triangulation and named holes.
count=0;rows=[]
for m in g['meshes']:
 name=m['name'];assert name in assembly['parts'],(name,assembly['parts'].keys());source=assembly['parts'][name]['mesh'];known=set()
 for ident,face in source['faces'].items():
  for i,vert in enumerate(face['vertices']):
   known.add((face['material'],tuple(map(f32,source['vertices'][str(vert)])),tuple(map(f32,face['corner_uvs'][i])),tuple(map(f32,source['game_attributes']['uv1'][ident][i])),tuple(map(f32,source['game_attributes']['colors'][ident][i]))))
 triangles=0;seen=set()
 for prim in m['primitives']:
  attrs=prim['attributes'];assert {'POSITION','NORMAL','TANGENT','TEXCOORD_0','TEXCOORD_1','COLOR_0'}<=attrs.keys();channels={k:values(v) for k,v in attrs.items()};num=len(channels['POSITION']);assert all(len(v)==num for v in channels.values());assert num%3==0
  material=int(g['materials'][prim['material']]['name'].split('_')[-1])
  for i in range(num):
   record=(material,channels['POSITION'][i],channels['TEXCOORD_0'][i],channels['TEXCOORD_1'][i],channels['COLOR_0'][i]);assert record in known,(name,record);seen.add(record)
   normal=channels['NORMAL'][i];tangent=channels['TANGENT'][i];assert abs(sum(x*x for x in normal)-1)<2e-5;assert abs(sum(x*x for x in tangent[:3])-1)<2e-5;assert abs(sum(x*y for x,y in zip(normal,tangent)))<2e-5;assert tangent[3] in [-1,1]
  for channel in ['TEXCOORD_0','TEXCOORD_1']:
   for i in range(0,num,3):
    x,y,z=channels[channel][i:i+3];assert abs((y[0]-x[0])*(z[1]-x[1])-(y[1]-x[1])*(z[0]-x[0]))>1e-12,(name,channel,i)
  triangles+=num//3;count+=num
 expected=sum(len(f['vertices'])+2*len(f.get('hole_starts',[]))-2 for f in source['faces'].values());assert triangles==expected
 assert known<=seen,(name,'source corner missing from export')
 rows.append(dict(mesh=name,triangles=triangles))
options=json.loads((D.parents[1]/'export-options.json').read_text())
for material in g['materials']:
 source=options['materials'][material['name'].split('_')[-1]];pbr=material['pbrMetallicRoughness']
 assert max(abs(a-b) for a,b in zip(pbr['baseColorFactor'],source['base_color']))<1e-6
 assert abs(pbr['metallicFactor']-source['metallic'])<1e-6 and abs(pbr['roughnessFactor']-source['roughness'])<1e-6
 assert material.get('doubleSided',False)==source['double_sided']
report=dict(status='pass',glb_sha256=hashlib.sha256(raw).hexdigest(),meshes=rows,corner_records=count,all_exported_position_uv0_uv1_color_tuples_match_source_after_f32=True,all_source_corner_records_present=True,pbr_materials_match_options=True,normal_tangent_frames_valid=True,no_collapsed_uv_triangles=True,scope='source-corner association and triangle counts; no atlas nonoverlap or uniform-density claim')
(D/'independent-export-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
