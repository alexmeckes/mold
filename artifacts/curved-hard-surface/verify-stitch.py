#!/usr/bin/env python3
"""Explicit two-chart seam stitching through the public JSONL protocol."""
import json,subprocess
from pathlib import Path
D=Path(__file__).resolve().parent;O=D/'verified/stitch';O.mkdir(parents=True,exist_ok=True)
p=subprocess.Popen([str(D.parents[1]/'target/release/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);rev=0;records=[]
def call(r,ok=True):
 global rev
 p.stdin.write(json.dumps(r)+'\n');p.stdin.flush();v=json.loads(p.stdout.readline());records.append(dict(request=r,response=v if not v['ok'] else dict(ok=True)));assert v['ok']==ok,v
 if not ok:return v
 x=v['result'];rev=x.get('current_revision',x.get('revision',rev));return x
def op(n,o,ok=True):return call(dict(command='apply',request_id=n,expected_revision=rev,commands=[dict(command='operation',operation=o)]),ok)
def game(n,e):return op(n,dict(kind='game',parameters=e))
game('grid',dict(kind='create',surface=dict(kind='grid',size=[2,1],divisions=[2,1]),origin=[0,0,0],material=0))
m=call(dict(command='get_mesh'))['mesh'];ids=sorted(map(int,m['faces']));faces=m['faces'];shared=set(faces[str(ids[0])]['vertices'])&set(faces[str(ids[1])]['vertices']);assert len(shared)==2
corner=next(i for i,v in enumerate(faces[str(ids[0])]['vertices']) if {v,faces[str(ids[0])]['vertices'][(i+1)%4]}==shared)
for n,e in [('uv1',dict(kind='unwrap_disk',channel=1,padding=.04)),('colors',dict(kind='set_colors',rgba=[.2,.4,.6,1]))]:game(n,dict(kind='edit',faces=ids,edit=e))
uvs=faces[str(ids[1])]['corner_uvs'];op('offset_chart',dict(kind='set_corner_uvs',parameters=dict(face=ids[1],uvs=[[u+2,v] for u,v in uvs])))
before=call(dict(command='get_mesh'))['mesh'];game('stitch',dict(kind='edit',faces=ids,edit=dict(kind='stitch_uv',channel=0,face_index=0,corner=corner)));after=call(dict(command='get_mesh'))['mesh'];assert before['game_attributes']==after['game_attributes'];assert before['vertices']==after['vertices']
for v in shared:
 values=[after['faces'][str(i)]['corner_uvs'][after['faces'][str(i)]['vertices'].index(v)] for i in ids];assert values[0]==values[1],values
bad=dict(kind='game',parameters=dict(kind='edit',faces=ids,edit=dict(kind='stitch_uv',channel=0,face_index=0,corner=99)));op('invalid_corner',bad,False);assert call(dict(command='get_mesh'))['mesh']==after
(O/'mesh.json').write_text(json.dumps(after,indent=2));(O/'requests.json').write_text(json.dumps(records,indent=2));(O/'report.json').write_text(json.dumps(dict(shared_endpoints_exact=True,uv1_colors_preserved=True,invalid_corner_atomic=True),indent=2));p.stdin.close();assert p.wait(timeout=30)==0;print('stitch acceptance passed')
