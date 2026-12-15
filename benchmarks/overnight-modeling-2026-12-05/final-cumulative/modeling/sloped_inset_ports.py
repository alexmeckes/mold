"""Two-port roof with a 3:4 slope. Independently derive intrinsic rim locations and material volume."""
import argparse
import json
from fractions import Fraction as F
from pathlib import Path
from curved_two_ports import Client, KernelError, grid, point3, resolved, volume
W=F(5,64)
DEPTHS=(F(0),-F(5,128))
def section(w):
    return (F(25,4)-2*w)*(3-2*w)-2*(F(5,4)+2*w)*(1+2*w)
def cap_point(p,depth):
    x,y,z=p
    sx=sy=0
    if abs(x)==F(5,2): sx=-1 if x>0 else 1
    if abs(y)==F(3,2): sy=-1 if y>0 else 1
    for xc in (-1,1):
        if abs(x-xc)==abs(y)==F(1,2):
            sx=1 if x>xc else -1
            sy=1 if y>0 else -1
    assert sx or sy
    # Along the roof the positive unit X axis is (4,0,3)/5,
    # the normal (-3,0,4)/5. An inner rim expands into material.
    return x+sx*W*F(4,5)-depth*F(3,5),y+sy*W,z+sx*W*F(3,5)+depth*F(4,5)
def run(a):
    rows={}
    for ref in (True,False):
        for depth in DEPTHS:
            with Client(a.binary.resolve(),reference=ref) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                program=grid()
                pos=program['steps'][0]['action']['params']['positions']
                for n,v in enumerate(pos):v[2]=v[0]*.75 if n<24 else -4
                c.apply([dict(command='define_program',program=program),dict(command='bake_program')],request_id='slope')
                orig=c.call(dict(command='get_mesh'))['mesh']
                top=resolved(c,'armor.group_top')
                assert len(top)==26
                oldpoints={v:point3(orig,v) for f in top for v in orig['faces'][str(f)]['vertices']}
                assert len(oldpoints)==24 and all(z==x*F(3,4) for x,y,z in oldpoints.values())
                holes=[]
                for name,xc in [('sensor',-1),('coolant',1)]:
                    edges=[int(k) for k,e in orig['edges'].items() if all(v in oldpoints and abs(oldpoints[v][0]-xc)==abs(oldpoints[v][1])==F(1,2) for v in e['vertices'])]
                    assert len(edges)==4
                    holes.append(dict(name=name,edges=edges))
                rings=[dict(width=float(W),depth=float(depth))]
                kwargs=dict(faces=top,params=dict(rings=rings))
                if a.new:
                    kwargs.update(holes=holes)
                    kwargs['params']['direction']=[-3,0,4]
                op=dict(kind='inset_perforated_surface_region' if a.new else 'inset_surface_region',parameters=kwargs)
                rev=c.revision
                row=dict(original_volume=str(volume(orig)),normal=[-0.6,0,0.8],width=str(W),depth=str(depth),ideal_cap_area=str(section(W)))
                assert volume(orig)==52
                try:c.apply([dict(command='operation',operation=op,output_prefix='flange')],request_id='inset')
                except KernelError as e:
                    if a.new:raise
                    assert 'disk' in str(e) and c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==orig
                    row['old_disk_rejection']=str(e)
                else:
                    assert a.new
                    mesh=c.call(dict(command='get_mesh'))['mesh']
                    expected={cap_point(p,depth) for p in oldpoints.values()}
                    caps=resolved(c,'flange.cap')
                    actual={point3(mesh,v) for f in caps for v in mesh['faces'][str(f)]['vertices']}
                    assert actual==expected,(actual-expected,expected-actual)
                    assert len(caps)==26
                    difference=volume(mesh)-volume(orig)
                    analytic=depth*(section(0)+4*section(W/2)+section(W))/6
                    assert difference==analytic,(difference,analytic)
                    for name,x in [('sensor',-1),('coolant',1)]:
                        assert c.call(dict(command='ray_cast',origin=[x,0,6],direction=[0,0,-1]))['hit'] is None,name
                    assert {k:f for k,f in orig['faces'].items() if int(k) not in top}.items() <= mesh['faces'].items()
                    row.update(cap_vertices=len(actual),cap_faces=len(caps),protected_faces=37,actual_volume_change=str(difference),both_bores_open=True)
                rows[backend+'/'+str(depth)]=row
    a.out.write_text(json.dumps(rows,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ('binary','out'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--new',action='store_true');run(p.parse_args())
