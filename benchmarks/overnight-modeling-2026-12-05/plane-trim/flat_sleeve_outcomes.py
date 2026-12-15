"""Record each outcome of the original flat-ended asymmetric housing without relaxing a guard."""
import argparse,json,sys
from pathlib import Path
from trim_oracle import B,SX,SY,H,F,RIM,BORE,source_program,audit_side_fields,protected,moments
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError

def run(args):
    m,mx,my=[a-b for a,b in zip(moments(RIM),moments(BORE))]
    lower=m*F(B)+mx*F(SX)+my*F(SY)
    records={}
    for ref in (True,False):
        for side in ('negative','positive'):
            with Client(args.binary,reference=ref) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                c.apply([dict(command='define_program',program=source_program())],request_id='source')
                c.apply([dict(command='bake_program')],request_id='freeze')
                mesh=c.call(dict(command='get_mesh'))['mesh']; rev=c.revision
                fs=[int(f) for f,v in mesh['faces'].items() if v['material']==5]
                assert len(fs)==32
                p=dict(plane=dict(origin=[0,0,B],normal=[-SX,-SY,1.]),keep=side,cap=True,material=79,max_rounding_error=1e-6)
                try:
                    c.apply([dict(command='operation',output_prefix='rim',operation=dict(kind='plane_trim',parameters=dict(faces=fs,params=p)))],request_id='trim')
                except KernelError as e:
                    msg=str(e); assert 'binary32 conversion exceeds authored L-infinity or local feature bound' in msg,msg
                    assert c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==mesh
                    records[backend+'/'+side]=dict(result='rejected atomically',diagnostic=msg,authored_budget=1e-6)
                    continue
                dst=c.call(dict(command='get_mesh'))['mesh']; protected(mesh,dst); audit_side_fields(dst)
                expected=float((lower if side=='negative' else m*F(H)-lower)+F(1,4))
                actual=c.inspect()['mesh']['signed_volume']
                assert abs(actual-expected)<2e-5
                records[backend+'/'+side]=dict(result='published',expected_volume=expected,actual_volume=actual)
    args.out.write_text(json.dumps(records,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    run(p.parse_args())
