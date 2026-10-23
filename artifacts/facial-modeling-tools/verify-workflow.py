#!/usr/bin/env python3
"""Recompute facial workflow equality, executable/driver provenance and export checks."""
import argparse
import hashlib
import json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
HERE=Path(__file__).resolve().parent

def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def read(p):return json.loads(p.read_text())
def local(p):
    p=Path(p)
    if p.exists():return p
    if '/geometry/' in str(p):return ROOT/str(p).split('/geometry/',1)[1]
    return ROOT/p

def compare(left,right):
    out={'meshes':[],'glbs':[]}
    for pattern,key in [('*.mesh.json','meshes'),('*.glb','glbs')]:
        paths=sorted(p.relative_to(left) for p in left.rglob(pattern))
        assert paths and paths==sorted(p.relative_to(right) for p in right.rglob(pattern))
        for rel in paths:
            a,b=left/rel,right/rel
            assert (read(a)==read(b) if key=='meshes' else a.read_bytes()==b.read_bytes()),str(rel)
            out[key].append({'reference':str(a.relative_to(ROOT)),'gpu':str(b.relative_to(ROOT)),'sha256':digest(a)})
    return out

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ['head','deformation','schema','checks','validators','out']:parser.add_argument('--'+name,type=Path,required=True)
    parser.add_argument('--binary',type=Path,required=True)
    a=parser.parse_args()
    for name in ['head','deformation','schema','checks','validators','out','binary']:setattr(a,name,getattr(a,name).resolve())
    assert not a.out.exists(),'fresh output required'
    evidence={k:read(getattr(a,k)/'report.json') for k in ['head','deformation','schema']}
    assert all(r['status']=='pass' for r in evidence.values())
    binary=digest(a.binary)
    for name,r in evidence.items():
        assert r.get('sha256',r.get('binary_sha256'))==binary
        assert r['driver_sha256']==digest(HERE/f'verify-{name}.py')
        for path,sha in r.get('helper_sha256',{}).items():assert digest(local(path))==sha
    checks=read(a.checks/'summary.json');assert checks['status']=='pass';assert all(x['exit_code']==0 for x in checks['checks']);assert checks['binary_sha256']==binary;assert checks['reference_smoke']==checks['gpu_smoke']=='pass' and checks['gpu_reference_mesh_exact']
    for name,report in [('head',evidence['head']),('deformation',evidence['deformation'])]:
        for case,r in report['checks'].items():
            if not isinstance(r,dict) or 'backend' not in r:continue
            assert (r['backend']=='explicit-reference')==case.startswith('reference')
            if not case.startswith('reference'):assert r['adapter']['backend']=='Metal'
    for backend in ['reference','gpu']:
        native=a.head/backend/'head.native.json'
        r=evidence['deformation']['checks'][f'{backend}_head']
        assert local(r['source']).resolve()==native.resolve()
        assert digest(native)==r['source_sha256']
        assert digest(a.head/backend/'head-source.obj')==evidence['head']['checks'][backend]['source_obj_sha256']
    comparisons={'head':compare(a.head/'reference',a.head/'gpu')}
    for case in ['fixture','head']:comparisons[f'deformation_{case}']=compare(a.deformation/f'reference-{case}',a.deformation/f'gpu-{case}')
    validators=read(a.validators);validated={}
    for f in validators['files']:
        p=local(f['path']);assert digest(p)==f['sha256'];issues=f['report']['issues'];assert issues['numErrors']==0 and issues['numWarnings']==0;validated[str(p.resolve())]=True
    for c in comparisons.values():
        for g in c['glbs']:
            for side in ['reference','gpu']:assert str(local(g[side]).resolve()) in validated
    report={'status':'pass','optimization':'paused','binary_sha256':binary,'driver_sha256':digest(Path(__file__)),'comparisons':comparisons,'mesh_pairs':sum(len(c['meshes']) for c in comparisons.values()),'glb_pairs':sum(len(c['glbs']) for c in comparisons.values()),'validated_glbs':len(validated),'head_native_continuation_hash_verified':True,'reports':{k:{'path':str((getattr(a,k)/'report.json').relative_to(ROOT)),'sha256':digest(getattr(a,k)/'report.json')} for k in evidence}}
    with a.out.open('x') as stream:json.dump(report,stream,indent=2);stream.write('\n')
    print(json.dumps({k:v for k,v in report.items() if k not in ['comparisons','reports']},indent=2))
if __name__=='__main__':main()
