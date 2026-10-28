#!/usr/bin/env python3
"""Additional strict represented-slope gate; inputs and bounds come from the frozen run."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re


def slope(triangle):
    a,b,c=triangle
    x1,y1,z1=[b[i]-a[i] for i in range(3)]
    x2,y2,z2=[c[i]-a[i] for i in range(3)]
    area2=x1*y2-y1*x2
    if area2<=0:return None
    return math.hypot((z1*y2-z2*y1)/area2,(x1*z2-x2*z1)/area2)


def verify(workflow):
    controls=json.loads((workflow/'authored-controls.json').read_text())
    results={}
    for mode in ['reference','gpu']:
        for case,c in controls.items():
            path=workflow/mode/case/'closed-viewer.html'
            raw=path.read_bytes()
            snapshot=json.loads(re.search(r'id="mesh-data">(.*?)</script>',raw.decode(),re.S).group(1))
            values=[]
            for tri,name in zip(snapshot['triangles'],snapshot['triangle_faces']):
                if name.startswith('approach:'):
                    value=slope([snapshot['positions'][i] for i in tri])
                    if value is not None:values.append(value)
            bound=c['bounds']['max_approach_grade']
            assert values and all(math.isfinite(v) and v<=bound for v in values),(mode,case,'represented approach slope',max(values,default=None),bound)
            results[mode+'/'+case]=dict(top_triangles=len(values),minimum=min(values),maximum=max(values),authored_bound=bound,
                snapshot_sha256=hashlib.sha256(raw).hexdigest())
    return dict(status='passed',cases=results,checker_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        scope='Every represented upward approach triangle, strict frozen grade bound with no tolerance addition; no navigation or accessibility claim')


def calibration():
    assert abs(slope([[0,0,0],[1,0,0],[0,1,.125]])-.125)<1e-15
    # Sub-micrometre absolute height error can still hide an excessive local slope.
    assert slope([[0,0,0],[1,0,0],[0,1e-8,1e-7]])>.16
    assert slope([[0,0,0],[0,1,0],[1,0,0]]) is None


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('workflow',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args();calibration();result=verify(args.workflow)
    with args.out.open('x') as f:json.dump(result,f,indent=2);f.write('\n')
    print(json.dumps(result,indent=2))
