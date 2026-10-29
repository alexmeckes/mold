from pathlib import Path
import json,sys,hashlib
root=Path.cwd();out=Path(sys.argv[1]);out.mkdir()
sys.path.insert(0,str(root/'sdk/python'))
from mesh_kernel import Client,KernelError
outer=[[0,0],[10,0],[10,8],[5,6],[0,8]]
holes=[dict(name='left',points=[[1,1],[1,2],[2,1]]),dict(name='right',points=[[7,1],[7,3],[9,1]])]
for p in outer+[p for h in holes for p in h['points']]:p[0]+=0.1;p[1]+=1/7
profile=dict(outer=outer,holes=holes,uv1=True)
request=dict(command='precise_apply',request_id='solid',expected_revision=0,commands=[dict(command='precise_profile_solid',profile=profile,params=dict(kind='draft',height=2.25,top_offset=0),output_prefix='body')])
reports=[];meshes=[]
for reference in (True,False):
 with Client(Path(sys.argv[2]),reference=reference) as client:
  caps=client.call(dict(command='capabilities'))
  assert (caps['backend']=='explicit-reference')==reference
  if not reference:assert caps['adapter']
  client.call(dict(command='precise_begin',expected_revision=0))
  receipt=client.call(request)
  mesh=client.call(dict(command='precise_get_mesh'))['mesh'];meshes.append(mesh)
  volume=0;owners={}
  for f in mesh['faces'].values():
   ids=f['vertices'];p=[mesh['vertices'][str(v)] for v in ids]
   ts=[[0,1,2]] if len(ids)==3 else ([[0,1,3],[1,2,3]] if f.get('quad_diagonal')=='one_three' else [[0,1,2],[0,2,3]])
   for t in ts:
    a,b,c=[p[i] for i in t];volume+=sum(a[i]*(b[(i+1)%3]*c[(i+2)%3]-b[(i+2)%3]*c[(i+1)%3]) for i in range(3))/6
   for a,b in zip(ids,ids[1:]+ids[:1]):owners.setdefault(tuple(sorted((a,b))),[]).append((a,b))
  assert all(len(v)==2 and v[0]==v[1][::-1] for v in owners.values())
  euler=len(mesh['vertices'])-len(mesh['edges'])+len(mesh['faces']);assert euler==-2
  assert abs(volume-151.875)<1e-10,volume
  assert [0.1,1/7,0] in mesh['vertices'].values()
  reports.append(dict(backend=caps['backend'],adapter=caps['adapter'],volume=volume,expected_volume=151.875,euler=euler))
  (out/('reference.json' if reference else 'gpu.json')).write_text(json.dumps(dict(request=request,receipt=receipt,mesh=mesh),indent=2)+'\n')
assert meshes[0]==meshes[1]
(out/'summary.json').write_text(json.dumps(dict(status='passed',exact_cpu_gpu_mesh=True,checks=reports,binary_sha256=hashlib.sha256(Path(sys.argv[2]).read_bytes()).hexdigest()),indent=2)+'\n');print(reports)
