"""A rigid translation can lose a source height before the binary64 target is audited."""
import argparse,json
from pathlib import Path
from fractions import Fraction as F
from curved_two_ports import Client,KernelError,resolved

def run(a):
    delta=F(1,2**90);eps=delta/4
    # The protected triangle lies on z=1+(x+eps)/(1+eps). Its edge at
    # z=1 is outside the copied patch (x>=0). At y=1/4 the two triangles
    # overlap through x in [0,1/2], containing the exact target intersection.
    cross_x=delta*(1+eps)-eps
    assert 0<cross_x<F(1,2) and 1+delta==1+(cross_x+eps)/(1+eps)
    assert float(1+delta)==1 and 1+delta!=1
    rows={}
    for ref in (True,False):
        for case in ('absorbed','representable'):
            h=delta if case=='absorbed' else F(0)
            with Client(a.binary.resolve(),reference=ref) as c:
                stock=dict(positions=[[0,0,float(h)],[1,0,float(h)],[0,1,float(h)],[1,1,float(h)]],faces=[[0,1,2],[1,3,2]],coordinate_bound=4,max_rounding_error=0,material=5,face_groups=dict(roof=[0]))
                shim=dict(positions=[[-float(eps),.125,1],[-float(eps),.5,1],[1,.25,2]],faces=[[0,1,2]],coordinate_bound=4,max_rounding_error=0,material=88)
                steps=[dict(name='stock',action=dict(kind='indexed_surface',params=stock)),dict(name='shim',action=dict(kind='indexed_surface',params=shim))]
                if not a.new:
                    manual=dict(positions=[[0,0,1],[1,0,1],[0,1,1]],faces=[[0,1,2]],coordinate_bound=4,max_rounding_error=0,material=5)
                    steps.append(dict(name='copy',action=dict(kind='indexed_surface',params=manual)))
                p=dict(version=1,parameters={},steps=steps)
                c.apply([dict(command='define_program',program=p),dict(command='bake_program')],request_id='setup')
                assert not c.call(dict(command='intersections'))['intersections']
                row=dict(binary64_target='1',intended_height=str(1+h),exact_cross_x=str(cross_x) if h else None,rounded_intersections=0)
                if a.new:
                    m=c.call(dict(command='get_mesh'))['mesh'];rev=c.revision
                    op=dict(kind='copy_face_region',parameters=dict(faces=resolved(c,'stock.group_roof'),offset=[0,0,1]))
                    try:c.apply([dict(command='operation',operation=op,output_prefix='cover')],request_id='raise')
                    except KernelError as e:
                        assert h and ('contact' in str(e).lower() or 'represent' in str(e).lower() or 'binary64' in str(e).lower()),e
                        assert c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==m
                        row['error']=str(e)
                    else:assert not h,'physically intersecting translation accepted'
                rows[c.call(dict(command='capabilities'))['backend']+'/'+case]=row
    a.out.write_text(json.dumps(rows,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for k in ('binary','out'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--new',action='store_true');run(p.parse_args())
