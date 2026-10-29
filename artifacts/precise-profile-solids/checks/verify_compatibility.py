from pathlib import Path
import gzip, hashlib, json, sys
root=Path.cwd(); out=Path(sys.argv[1]); out.mkdir()
sys.path.insert(0,str(root/'sdk/python'))
from mesh_kernel import Client
paths=[
 'artifacts/precise-feature-stack/canopy/reference/source.precise.json',
 'artifacts/precise-feature-stack/canopy/reference/changed/canopy.precise.json.gz',
 'artifacts/precise-feature-stack/canopy/reference/returned/canopy.precise.json.gz',
]
results=[]
for i,name in enumerate(paths):
 p=root/name; raw=gzip.decompress(p.read_bytes()) if p.suffix=='.gz' else p.read_bytes()
 old=out/f'input-{i}.json'; old.write_bytes(raw)
 reopened=out/f'reopened-{i}.json'
 with Client(Path(sys.argv[2]),reference=True,timeout=900) as c:
  caps=c.call(dict(command='capabilities'));assert caps['backend']=='explicit-reference'
  c.call(dict(command='precise_begin',expected_revision=0))
  c.call(dict(command='precise_load',expected_revision=0,path=str(old)))
  c.call(dict(command='precise_save',path=str(reopened)))
  assert reopened.read_bytes()==raw, name
 results.append(dict(source=name,sha256=hashlib.sha256(raw).hexdigest(),native_bytes_unchanged=True))
summary=dict(status='passed',executor='explicit-reference',binary_sha256=hashlib.sha256(Path(sys.argv[2]).read_bytes()).hexdigest(),checks=results)
(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2))
