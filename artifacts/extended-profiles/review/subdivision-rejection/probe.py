import json,math,struct,pathlib,collections
P=pathlib.Path('artifacts/local/extended-profile-attempt-2/reference/shell/mesh.json');m=json.load(open(P));v={int(k):q for k,q in m['vertices'].items()};faces={int(k):f['vertices'] for k,f in m['faces'].items()};edges={tuple(sorted(e['vertices'])):e for e in m['edges'].values()}
minimum=min(math.dist(v[a],v[b]) for a,b in edges);tol=minimum*1e-5;fw={f:{i:1/len(ids) for i in ids} for f,ids in faces.items()};inc=collections.defaultdict(list);ve=collections.defaultdict(list);vf=collections.defaultdict(list)
for f,ids in sorted(faces.items()):
 for a,b in zip(ids,ids[1:]+ids[:1]):inc[tuple(sorted((a,b)))].append(f)
 for a in ids:vf[a].append(f)
for a,b in sorted(inc):ve[a].append((a,b));ve[b].append((a,b))
def add(out,weights,s):
 for i,w in sorted(weights.items()):out[i]=out.get(i,0)+w*s
fails=[];allstats=collections.defaultdict(lambda:[0,0.])
def check(kind,id,w):
 base=v[min(w)];p=[base[k]+sum(weight*(v[i][k]-base[k]) for i,weight in sorted(w.items())) for k in range(3)];q=[struct.unpack('f',struct.pack('f',x))[0] for x in p];err=max(abs(a-b) for a,b in zip(p,q));allstats[kind][0]+=1;allstats[kind][1]=max(allstats[kind][1],err)
 if err>tol:fails.append(dict(kind=kind,id=id,error=err,ratio=err/tol,target=p,weights=w))
for f,w in sorted(fw.items()):check('face',f,w)
for pair,adj in sorted(inc.items()):
 w={}
 if len(adj)==1 or edges[pair]['crease']==1:w={i:.5 for i in pair}
 else:
  for i in pair:add(w,{i:1.},.25)
  for f in adj:add(w,fw[f],.25)
 check('edge',pair,w)
for a in sorted(v):
 hard=[(b if a==c else c) for c,b in ve[a] if len(inc[(c,b)])==1 or edges[(c,b)]['crease']==1]
 if len(hard)>=3:w={a:1.}
 elif len(hard)==2:w={a:.75,hard[0]:.125,hard[1]:.125}
 else:
  n=len(ve[a]);w={}
  for f in sorted(vf[a]):add(w,fw[f],1/(n*n))
  for pair in ve[a]:add(w,{i:.5 for i in pair},2/(n*n))
  add(w,{a:1.},(n-3)/n)
 check('vertex',a,w)
out={'minimum_edge':minimum,'tolerance':tol,'stats':allstats,'failures':fails};pathlib.Path('artifacts/local/extended-subdivision-probe-20261024-1/stencils.json').write_text(json.dumps(out,indent=2));print('tolerance',tol,'stats',dict(allstats),'failures',len(fails));print(json.dumps(fails[:8],indent=2))
