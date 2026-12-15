#!/usr/bin/env python3
"""Reproducible control generation; never uses contestant output or native tools."""
import argparse
from datetime import datetime,timezone
import hashlib,json
from pathlib import Path
import numpy as np
from targets import CASES,LIMITS,TOL,target,write_obj,cells
from grade import Mesh,grade

def subdivide(v,f):
    v=v.tolist(); out=[]
    for a,b,c in f:
        j=len(v); v.append(((np.asarray(v[a])+v[b]+v[c])/3).tolist())
        out.extend([(a,b,j),(b,c,j),(c,a,j)])
    return np.asarray(v),np.asarray(out)

def permute(v,f):
    rng=np.random.default_rng(86311); order=rng.permutation(len(v)); inverse=np.argsort(order)
    return v[order],inverse[f[rng.permutation(len(f))]]

def main():
    p=argparse.ArgumentParser(); p.add_argument('--out',type=Path,required=True); a=p.parse_args()
    a.out.mkdir(parents=True,exist_ok=False)
    results=[]
    for c in CASES:
        for s in ['initial','revised']:
            v,f=target(c,s); lo=v.min(0); hi=v.max(0)
            bv,bf=cells([tuple(lo)+tuple(hi)])
            cv,cf=cells([tuple(lo+.3*(hi-lo))+tuple(lo+.4*(hi-lo))])
            ov,of=target(c,'revised' if s=='initial' else 'initial')
            sv,sf=subdivide(v,f); sv,sf=permute(sv,sf)
            # 1/4 tolerance translation is a nonexact accepted positive, not just self-comparison.
            controls=[('exact',v,f,True),('subdivided_permuted',sv,sf,True),('within_tolerance',v+TOL[c]*.25,f,True),
                ('wrong_stage',ov,of,False),('filled_bounds',bv,bf,False),('missing_face',v,f[:-1],False),
                ('duplicate_face',v,np.vstack([f,f[0]]),False),('reversed_face',v,np.vstack([f[0][::-1],f[1:]]),False),
                ('nested_internal_shell',np.vstack([v,cv]),np.vstack([f,cf+len(v)]),False),
                ('out_of_tolerance',v+np.array([4*TOL[c],0,0]),f,False)]
            bigv,bigf=v,f
            while len(bigf)<=LIMITS[c]: bigv,bigf=subdivide(bigv,bigf)
            controls.append(('triangle_budget',bigv,bigf,False))
            for name,x,y,want in controls:
                stem=f'{c}-{s}-{name}'; path=a.out/(stem+'.obj'); write_obj(path,x,y)
                r=grade(c,s,path); (a.out/(stem+'.json')).write_text(json.dumps(r,indent=2)+'\n')
                results.append({'case':c,'stage':s,'control':name,'expected_pass':want,'actual_pass':r['passed'],'matched':r['passed']==want,
                                'obj_sha256':hashlib.sha256(path.read_bytes()).hexdigest()})
                if r['passed']!=want: print('CONTROL_MISMATCH',stem,r['errors'],flush=True)
    result={'schema':'confirmation-v3-control-summary-1','passed':all(r['matched'] for r in results),'controls':len(results),
        'positive_controls':sum(r['expected_pass'] for r in results),'negative_controls':sum(not r['expected_pass'] for r in results),
        'executor':'python3 + numpy; curator; no kernel, Blender, GPU, build, network or contestants',
        'results':results}
    (a.out/'summary.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items() if k!='results'})); raise SystemExit(0 if result['passed'] else 1)
if __name__=='__main__': main()
