#!/usr/bin/env python3
"""Compare these fixtures despite revision-scoped allocator IDs.

Require unique exact f64 position keys, oriented face/corner correspondence,
undirected edge correspondence and every typed f32 attribute bit. Ignore only
allocator next_id and entity numbering. Raise rather than merge coincident IDs.
"""
import gzip
import hashlib
import json
import struct
import sys


def read(path):
    opener=gzip.open if str(path).endswith('.gz') else open
    with opener(path,'rt') as stream:return json.load(stream)


def field(value):
    if isinstance(value,float):return {'f32_bits':struct.pack('<f',value).hex()}
    if isinstance(value,list):return [field(v) for v in value]
    if isinstance(value,dict):return {k:field(v) for k,v in value.items()}
    return value


def signature(mesh):
    assert set(mesh)=={'vertices','edges','faces','next_id','game_attributes'}
    positions={key:struct.pack('<ddd',*point).hex() for key,point in mesh['vertices'].items()}
    assert len(set(positions.values()))==len(positions),'coincident positions require a topology-aware bijection'
    facekeys={key:json.dumps([positions[str(v)] for v in face['vertices']]) for key,face in mesh['faces'].items()}
    assert len(set(facekeys.values()))==len(facekeys)
    faces=sorted((facekeys[key],field({k:v for k,v in face.items() if k!='vertices'})) for key,face in mesh['faces'].items())
    edges=sorted((sorted(positions[str(v)] for v in edge['vertices']),field({k:v for k,v in edge.items() if k!='vertices'})) for edge in mesh['edges'].values())
    assert set(mesh['game_attributes'])<= {'uv1','colors'}
    attrs={channel:sorted((facekeys[key],field(value)) for key,value in entries.items()) for channel,entries in mesh['game_attributes'].items()}
    payload=dict(positions=sorted(positions.values()),faces=faces,edges=edges,attributes=attrs)
    return hashlib.sha256(json.dumps(payload,sort_keys=True,separators=(',',':')).encode()).hexdigest()


def triangle_traversal(mesh):
    positions={key:struct.pack('<ddd',*point).hex() for key,point in mesh['vertices'].items()}
    traversal=[]
    for face in mesh['faces'].values():
        ids=face['vertices'];assert len(ids)==4 and not face.get('hole_starts')
        diagonal=face.get('quad_diagonal')
        assert diagonal in (None,'zero_two','one_three')
        indices=((0,1,3),(1,2,3)) if diagonal=='one_three' else ((0,1,2),(0,2,3))
        traversal.extend(tuple(positions[str(ids[i])] for i in tri) for tri in indices)
    return traversal


def compare(a,b):
    left,right=signature(a),signature(b)
    assert left==right,'physical topology, positions or typed attributes differ'
    return dict(exact_f64_positions_and_f32_attribute_bits=True,oriented_faces_and_corners=True,
        undirected_edges=True,allocator_ids_excluded=True,position_bijection_verified=True,unresolved_duplicate_positions=0,represented_triangle_traversal_equal=triangle_traversal(a)==triangle_traversal(b),
        vertices=len(a['vertices']),faces=len(a['faces']),edges=len(a['edges']),
        physical_signature_sha256=left,next_id=[a['next_id'],b['next_id']])

if __name__=='__main__':print(json.dumps(compare(read(sys.argv[1]),read(sys.argv[2])),indent=2))
