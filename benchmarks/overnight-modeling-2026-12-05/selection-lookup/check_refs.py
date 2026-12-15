"""Time checking actual revision-scoped named geometry references on a retained smoothed head."""
import argparse
import hashlib
import json
import statistics
import subprocess
import time
from pathlib import Path

HEAD=Path("artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2.native.json")

def sha(blob):return hashlib.sha256(blob).hexdigest()
def wire(request):return json.dumps(request,separators=(",",":")).encode()+b"\n"

class Session:
    def __init__(self,binary):
        self.proc=subprocess.Popen([binary,'run','--reference'],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
    def ask(self,request,ok=True):
        self.proc.stdin.write(request); self.proc.stdin.flush()
        raw=self.proc.stdout.readline(); response=json.loads(raw)
        assert response['ok']==ok,response
        return raw,response.get('result',response)
    def close(self):
        self.proc.stdin.close()
        assert self.proc.wait(timeout=20)==0

def main(args):
    args.out.mkdir(parents=True,exist_ok=False);bins=[args.baseline.resolve(),args.candidate.resolve()]
    state=json.loads(HEAD.read_bytes())['payload'];c=state['content'];mesh=c['mesh']
    names={}
    for kind in ('vertex','edge','face'):
        options=[(len(v['entities']),name) for name,v in {**c['outputs'],**c['selections']}.items() if v['entities'] and all(e['kind']==kind for e in v['entities'])]
        if options:names[kind]=max(options)[1]
    assert names
    sessions=[Session(b) for b in bins]
    signature=None;encoded_refs=None;samples=[[],[]]
    try:
        for sess in sessions:
            sess.ask(wire(dict(command='load',expected_revision=0,path=str(HEAD.resolve()),detail='compact')))
            _,loaded=sess.ask(wire(dict(command='get_mesh')))
            assert loaded['mesh']==mesh
            refs=[]
            for kind,name in names.items():
                _,resolved=sess.ask(wire(dict(command='resolve',name=name)))
                values=resolved['references']
                for j in sorted({int(i*(len(values)-1)/7) for i in range(8)}):
                    v=values[j];assert v['entity']['kind']==kind
                    refs.append(v)
            rows=[wire(dict(command='check_ref',reference=v)) for v in refs]
            assert encoded_refs is None or encoded_refs==rows
            encoded_refs=rows
        errors=[]
        face_id=next(iter(mesh['faces']))
        assert face_id not in mesh['vertices']
        for wrong in [dict(refs[0],revision=0),dict(refs[0],entity=dict(kind='vertex',id=2**64-1)),
                      dict(refs[0],entity=dict(kind='vertex',id=int(face_id))) ]:
            pair=[sha(sess.ask(wire(dict(command='check_ref',reference=wrong)),False)[0]) for sess in sessions]
            assert pair[0]==pair[1];errors.append(pair[0])
        for pair in range(-1,args.pairs):
            for index in ([0,1] if pair%2==0 else [1,0]):
                begin=time.perf_counter_ns()
                result=[sessions[index].ask(request)[0] for request in encoded_refs]
                elapsed=(time.perf_counter_ns()-begin)/1e6
                check=sha(b''.join(result))
                if signature is None:signature=check
                assert check==signature
                if pair>=0:samples[index].append(elapsed)
        report=dict(scope='One alternating batch of actual successful check_ref JSONL calls on a fixed live CPU reference session. Named roles resolved outside timing. Timings include protocol parsing. Full mesh content checked after loading. Wrong-domain/missing and stale revision rejection responses verified separately.',
            named_roles=names,revision=state['revision'],checks_per_batch=len(encoded_refs),warmup_pairs=1,pairs=args.pairs,
            responses_sha256=signature,rejection_wire_sha256=errors,milliseconds=samples,median_ms=[statistics.median(v) for v in samples],
            frozen_native_sha256=sha(HEAD.read_bytes()),release_sha256=[sha(p.read_bytes()) for p in bins])
        (args.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
    finally:
        for sess in sessions:sess.close()

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for field in ('baseline','candidate','out'):parser.add_argument('--'+field,type=Path,required=True)
    parser.add_argument('--pairs',type=int,default=15)
    main(parser.parse_args())
