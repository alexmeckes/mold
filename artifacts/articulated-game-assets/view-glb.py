#!/usr/bin/env python3
"""Inspect this milestone's exported nonindexed GLB with the repository's local WebGL viewer.
Reads actual buffers, mesh references and node transforms; no scene reconstruction from manifests.
"""
import argparse, html, json, struct
from pathlib import Path
parser=argparse.ArgumentParser(description=__doc__);parser.add_argument("glb",type=Path);parser.add_argument("--title",default="Equipment crate · exported GLB");args=parser.parse_args()
file=args.glb;raw=file.read_bytes();n=int.from_bytes(raw[12:16],'little');g=json.loads(raw[20:20+n]);data=raw[28+n:]
identity=[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]
def mul(a,b):return [sum(a[k*4+r]*b[c*4+k] for k in range(4)) for c in range(4) for r in range(4)]
def transform(a,p,w=1):return [sum(a[c*4+r]*p[c] for c in range(3))+a[12+r]*w for r in range(3)]
def matrix(node):
 if 'matrix' in node:return node['matrix']
 x,y,z,w=node.get('rotation',[0,0,0,1]);tx,ty,tz=node.get('translation',[0,0,0]);sx,sy,sz=node.get('scale',[1,1,1])
 return [(1-2*y*y-2*z*z)*sx,(2*x*y+2*z*w)*sx,(2*x*z-2*y*w)*sx,0,(2*x*y-2*z*w)*sy,(1-2*x*x-2*z*z)*sy,(2*y*z+2*x*w)*sy,0,(2*x*z+2*y*w)*sz,(2*y*z-2*x*w)*sz,(1-2*x*x-2*y*y)*sz,0,tx,ty,tz,1]
def values(i):
 a=g['accessors'][i];v=g['bufferViews'][a['bufferView']];assert a['componentType']==5126 and a['type']=='VEC3'
 start=v.get('byteOffset',0)+a.get('byteOffset',0);stride=v.get('byteStride',12)
 return [struct.unpack_from('<fff',data,start+k*stride) for k in range(a['count'])]
s={'document':'exported GLB instances','revision':'1','backend':'Actual GLB buffers and node transforms; texture-independent geometry inspection','positions':[],'corner_normals':[],'triangles':[],'edges':[],'triangle_faces':[],'faces':[],'edge_count':0}
# Viewer is Z-up; this display rotation converts actual glTF Y-up world coordinates.
y_to_z=[1,0,0,0,0,0,1,0,0,-1,0,0,0,0,0,1]
def visit(index,parent):
 node=g['nodes'][index];world=mul(parent,matrix(node));display=mul(y_to_z,world)
 if 'mesh' in node:
  for pi,p in enumerate(g['meshes'][node['mesh']]['primitives']):
   assert p.get('mode',4)==4 and 'indices' not in p
   pos=values(p['attributes']['POSITION']);norm=values(p['attributes']['NORMAL']);base=len(s['positions']);s['positions'] += [transform(display,q) for q in pos]
   material=int(g['materials'][p['material']]['name'].split('_')[-1])
   for t in range(len(pos)//3):
    tri=[base+t*3+j for j in range(3)];fid=f'{node["name"]}/{pi}/{t}';s['triangles'].append(tri);s['triangle_faces'].append(fid);s['corner_normals'].append([transform(display,q,0) for q in norm[t*3:t*3+3]]);s['edges'] += [[tri[j],tri[(j+1)%3]] for j in range(3)];s['faces'].append({'id':fid,'vertex_count':3,'hole_count':0,'material':material,'quad_diagonal':None,'shading':'flat'})
 for child in node.get('children',[]):visit(child,world)
for i in g['scenes'][g.get('scene',0)]['nodes']:visit(i,identity)
s['edge_count']=len(s['edges'])
template=(Path(__file__).resolve().parents[2]/'crates/mesh-cli/assets/viewer.html').read_text()
html=template.replace('__MESH_SNAPSHOT__',json.dumps(s).replace('<','\\u003c')).replace('Geometry inspection',html.escape(args.title)).replace('This is an immutable snapshot. Edits run through the headless command interface.','Actual exported geometry with color-coded material groups. This viewer shows static geometry; use an engine import to inspect textures or animation.')
(file.parent/(file.stem+'-viewer.html')).write_text(html)
print(json.dumps({'instances':len([n for n in g['nodes'] if 'mesh' in n]),'meshes':len(g['meshes']),'triangles':len(s['triangles'])}))
