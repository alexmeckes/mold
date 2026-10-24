import sys,json,math
from pathlib import Path
sys.path.insert(0,str(Path.cwd()/'scripts'))
from check import Client,ROOT,save
out=ROOT/(sys.argv[1] if len(sys.argv)>1 else 'artifacts/local/connected-closed-stations-new');out.mkdir(parents=True)
xy=[(-1,-1),(1,-1),(1,1),(-1,1)]
lines=[f'v {x} {y} {z}' for z in [0,1,2] for x,y in xy]
for z in range(2):
 for i in range(4):
  a=z*4+i+1;b=z*4+(i+1)%4+1
  lines.append(f'f {a} {b} {b+4} {a+4}')
path=out/'source.obj';path.write_text('\n'.join(lines)+'\n')
meshes={};reports={}
for mode,reference in [('reference',True),('gpu',False)]:
 folder=out/mode;folder.mkdir();c=Client(ROOT/'target/release/mesh-cli',folder,reference)
 try:
  caps=c.call({'command':'capabilities'})
  c.call({'command':'import_obj','expected_revision':0,'path':str(path)})
  mesh=c.call({'command':'get_mesh'})['mesh']
  revision=c.call({'command':'inspect'})['revision']
  edges=[int(k) for k,e in mesh['edges'].items() if all(mesh['vertices'][str(v)][2]==1 for v in e['vertices'])]
  assert len(edges)==4
  c.call({'command':'apply','request_id':'stations','expected_revision':revision,'commands':[{'command':'operation','operation':{'kind':'insert_quad_chain_stations','parameters':{'edges':edges,'params':{'distances':[.3,2.7,6.2]}}},'output_prefix':'cut'}]})
  result=c.call({'command':'get_mesh'})['mesh'];meshes[mode]=result
  assert tuple(len(result[k]) for k in ['vertices','edges','faces'])==(21,35,14)
  assert len(c.call({'command':'resolve','name':'cut.edges.chain'})['references'])==7
  for i,p in enumerate([[-.7,-1,1],[1,-.3,1],[-1,.8,1]]):
   r=c.call({'command':'resolve','name':f'cut.vertices.station_{i}'})['references'];assert len(r)==1
   actual=result['vertices'][str(r[0]['entity']['id'])];assert max(abs(a-b) for a,b in zip(p,actual))<3e-8
  area=0.
  for f in result['faces'].values():
   assert len(f['vertices'])==4
   ps=[result['vertices'][str(v)] for v in f['vertices']]
   for inds in [(0,1,2),(0,2,3)]:
    a,b,cx=[ps[i] for i in inds];u=[b[i]-a[i] for i in range(3)];v=[cx[i]-a[i] for i in range(3)]
    n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];area+=math.sqrt(sum(x*x for x in n))/2
  assert abs(area-16)<1e-7
  reports[mode]={'backend':caps['backend'],'adapter':caps['adapter'],'vertices':21,'edges':35,'faces':14,'loop_edges':7,'area':area,'independent_station_positions':3}
 finally:c.close()
assert meshes['reference']==meshes['gpu']
save(out/'summary.json',{'status':'passed','exact_mesh_equality':True,'reports':reports})
print(json.dumps(reports))
