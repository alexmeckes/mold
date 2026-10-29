from pathlib import Path
import hashlib,json,re,subprocess,sys,unicodedata
from urllib.parse import unquote
ROOT=Path.cwd();out=Path('/Users/alexmeckes/Documents/ChatGPT/geometry/artifacts/local/precise-profile-solids-20261029T125334/docs')
changed=subprocess.check_output(['git','diff','--name-only'],text=True).splitlines()+['docs/precise-profile-solids.md']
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
