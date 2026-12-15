import argparse,hashlib,json,platform,statistics,subprocess
from pathlib import Path
p=argparse.ArgumentParser()
for n in ['baseline','candidate','out']: p.add_argument('--'+n,type=Path,required=True)
p.add_argument('--mesh',type=Path,action='append',required=True)
a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False)
summary=dict(method='Four AB/BA process pairs per real mesh, one untimed + six timed repetitions per process. All planning, serialization/equality and file IO outside timers. Finish includes device completion, readback, decoding and validation.',platform=platform.platform(),cases=[])
for i,mesh in enumerate(a.mesh):
    row=dict(mesh=str(mesh),sha256=hashlib.sha256(mesh.read_bytes()).hexdigest(),blocks=[[],[]])
    golden=None
    for pair in range(4):
        for j in ([0,1] if pair%2==0 else [1,0]):
            dest=a.out/f'{i}-{j}.mesh.json'
            data=json.loads(subprocess.check_output([str([a.baseline,a.candidate][j]),str(mesh),str(dest),'6']))
            blob=dest.read_bytes()
            if golden is None: golden=blob
            assert blob==golden
            row['blocks'][j].append(data)
    row['result_sha256']=hashlib.sha256(golden).hexdigest()
    row['median_ms']={k:[statistics.median(s[k] for block in blocks for s in block['samples']) for blocks in row['blocks']] for k in ['prepare_and_dispatch_ms','finish_ms','device_workflow_ms','cpu_reference_ms']}
    summary['cases'].append(row)
(a.out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
