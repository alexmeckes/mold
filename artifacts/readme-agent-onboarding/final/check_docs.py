from pathlib import Path
import hashlib,json,re,subprocess,sys,unicodedata
from urllib.parse import unquote
ROOT=Path.cwd();out=ROOT/'artifacts/local/readme-agent-onboarding-final'
changed=subprocess.check_output(['git','diff','--name-only'],text=True).splitlines()+['docs/current-status.md']
changed=[ROOT/p for p in changed if p.endswith('.md')]
files=list(dict.fromkeys([ROOT/'README.md',ROOT/'AGENTS.md',ROOT/'CONTRIBUTING.md',ROOT/'scripts/README.md',*sorted((ROOT/'docs').rglob('*.md')),*sorted((ROOT/'crates').glob('*/README.md')),*sorted((ROOT/'sdk').glob('*/README.md'))]))
def anchors(path):
 result=set();counts={};fence=None
 for line in path.read_text().splitlines():
  if re.match(r'^\s*(```|~~~)',line):
   mark=line.strip()[:3];fence=None if fence==mark else (mark if fence is None else fence)
   continue
  if fence:continue
  m=re.match(r'^#{1,6}\s+(.+?)\s*#*$',line)
  if not m:continue
  text=re.sub(r'\[([^]]+)\]\([^)]+\)',r'\1',m[1]).lower()
  slug=re.sub(r'[^\w\- ]','',text).replace(' ','-')
  n=counts.get(slug,0);counts[slug]=n+1;result.add(slug+(f'-{n}' if n else ''))
 result.update(re.findall(r'<a\s+(?:id|name)=[\"\x27]([^\"\x27]+)',path.read_text()))
 return result
paths=[];fragments=[];missing=[]
for p in files:
 for href in re.findall(r'\[[^\]]*\]\(([^)]+)\)',p.read_text()):
  href=href.split(' "',1)[0].strip('<>')
  if re.match(r'^[a-zA-Z][a-zA-Z+.-]*:',href):continue
  path,_,fragment=href.partition('#');target=(p.parent/unquote(path)) if path else p
  row=dict(source=str(p.relative_to(ROOT)),target=href)
  if path:
   paths.append(row)
   if not target.exists():missing.append(row);continue
  if fragment and p in changed and target.suffix=='.md':
   fragments.append(row)
   if unquote(fragment) not in anchors(target):missing.append(dict(row,reason='missing anchor'))
report=dict(status='passed' if not missing else 'failed',local_paths_checked=len(paths),changed_doc_fragments_checked=len(fragments),missing=missing)
(out/'links.json').write_text(json.dumps(report,indent=2)+'\n');print(report)
assert not missing
sys.path.insert(0,str(ROOT/'sdk/python'));from mesh_kernel import Client
binary=ROOT/'target/release/mesh-cli'
cases={p:Path(p).read_text().splitlines() for p in ['docs/examples/modeling.jsonl','docs/examples/precise-surface-solids.jsonl','docs/examples/precise-feature-stack.jsonl']}
for doc in ['README.md','docs/agent-guide.md']:
 content=Path(doc).read_text()
 groups=re.findall(r'```(?:jsonl|sh)\n(.*?)\n```',content,re.S)
 for i,g in enumerate(groups):
  lines=[line for line in g.splitlines() if line.startswith('{"command":')]
  if lines:cases[f'{doc}:block-{i}']=lines
results=[]
for name,lines in cases.items():
 records=[]
 with Client(binary,reference=True) as c:
  for line in lines:
   request=json.loads(line);result=c.call(request);records.append(dict(request=request,result=result))
  assert c.call(dict(command='capabilities'))['backend']=='explicit-reference'
 result=dict(case=name,requests=len(lines),status='passed',executor='explicit-reference')
 results.append(result)
 (out/(re.sub('[^a-zA-Z0-9_-]','_',name)+'.json')).write_text(json.dumps(records,indent=2)+'\n')
# Execute the SDK README's actual two-line use, using the root-relative binary.
with Client(binary,reference=True) as c:
 assert c.describe_operation('extrude')['operation']=='extrude'
 assert c.inspect()['revision']==0
results.append(dict(case='sdk/python/README.md',requests=2,status='passed',executor='explicit-reference'))
(out/'examples.json').write_text(json.dumps(dict(status='passed',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),checks=results),indent=2)+'\n')
print('Example sessions passed:',results)
