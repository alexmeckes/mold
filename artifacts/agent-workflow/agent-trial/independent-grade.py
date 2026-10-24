"""Independent analytic check of the saved box/extrusion trial; no kernel imports."""
from pathlib import Path
import json, math
from collections import Counter
p=Path(__file__).resolve().parent
m=json.loads((p/'final-mesh.json').read_text())['mesh']
v={int(k):x for k,x in m['vertices'].items()}; faces=m['faces']
assert (len(v),len(m['edges']),len(faces))==(12,20,10)
assert all(math.isfinite(c) for x in v.values() for c in x)
lo=[min(x[k] for x in v.values()) for k in range(3)]
hi=[max(x[k] for x in v.values()) for k in range(3)]
assert lo==[-1,-1,-1] and hi==[1,1,1.5]
assert {tuple(x) for x in v.values() if x[2]==-1}=={(x,y,-1) for x in [-1,1] for y in [-1,1]}
incidence=Counter(); directed=Counter(); volume=0
for f in faces.values():
    ids=f['vertices']; assert len(ids)==4 and not f.get('hole_starts')
    assert len(f['corner_uvs'])==4
    for a,b in zip(ids,ids[1:]+ids[:1]):
        incidence[tuple(sorted((a,b)))]+=1; directed[(a,b)]+=1
    a=v[ids[0]]
    for j in range(1,len(ids)-1):
        b=v[ids[j]]; c=v[ids[j+1]]
        cross=[b[1]*c[2]-b[2]*c[1], b[2]*c[0]-b[0]*c[2],b[0]*c[1]-b[1]*c[0]]
        volume+=sum(a[k]*cross[k] for k in range(3))/6
assert len(incidence)==20 and all(n==2 for n in incidence.values())
assert all(directed[(a,b)]==directed[(b,a)]==1 for a,b in incidence)
assert abs(volume-10)<1e-12
r=dict(passed=True,grader='independent Python analytic extrusion check',topology=[12,20,10],bounds=dict(min=lo,max=hi),signed_volume=volume,expected_volume=10,bottom_corners_exact=True,closed_oriented=True)
(p/'independent-grade.json').write_text(json.dumps(r,indent=2)+'\n'); print(json.dumps(r))
