"""Does an editable service-panel pocket retain the source and cutter lightmap charts?"""
import argparse,json,sys
from pathlib import Path
from fractions import Fraction as F
from curved_two_ports import Client,KernelError,resolved,point3
from parting_kerf import dot,cross
def volume(m):
    # Signed fan sums evaluate the integral of every planar oriented ring.
    total=F(0)
    for face in m['faces'].values():
        ring=face['vertices']
        bounds=[0,*face.get('hole_starts',[]),len(ring)]
        for start,end in zip(bounds,bounds[1:]):
            a=point3(m,ring[start])
            total+=sum(dot(a,cross(point3(m,ring[i]),point3(m,ring[i+1]))) for i in range(start+1,end-1))
    return total/6
def faces(step):
    return dict(source=dict(kind='output',step=step,role='faces'),entity_kind='face',min_count=6,max_count=6)
def box(name,size,scale,with_uv):
    steps=[dict(name=name,action=dict(kind='box',size=size))]
    if with_uv:steps.append(dict(name=name+'_lightmap',action=dict(kind='edit',target=faces(name),operation=dict(kind='game',edit=dict(kind='project_uv',channel=1,projection=dict(kind='box',scale=scale)))))) 
    return steps
def program(stock,tool,cut=True,x=0):
    steps=box('plate',[6,4,2],.25,stock)
    steps.append(dict(name='cutter',action=dict(kind='body',steps=box('tool',[2,2,2],.5,tool))))
    q=dict(kind='boolean_body',mode='difference',body='cutter',offset=[dict(parameter='tool_x'),0,1],matrix=[[1,0,0],[0,1,0],[0,0,1]],material=22)
    if cut:steps.append(dict(name='pocket',action=q))
    return dict(version=1,parameters=dict(tool_x=dict(value=x,min=-1,max=1)),steps=steps)
def check(c,x):
    m=c.call(dict(command='get_mesh'))['mesh'];stats=c.inspect()['mesh']
    assert volume(m)==44 and stats['components']==1 and stats['euler_characteristic']==2 and stats['boundary_edges']==0
    assert c.call(dict(command='ray_cast',origin=[x,0,3],direction=[0,0,-1]))['hit']['point']==[x,0,0]
    assert c.call(dict(command='ray_cast',origin=[-2.5,0,3],direction=[0,0,-1]))['hit']['point']==[-2.5,0,1]
    source=resolved(c,'pocket.source_surfaces');walls=resolved(c,'pocket.cut_surfaces')
    assert set(source).isdisjoint(walls) and set(source+walls)==set(map(int,m['faces']))
    assert all(m['faces'][str(id)]['material']==22 for id in walls)
    return dict(volume=44,pocket_depth=1,cut_faces=len(walls),plate_faces=len(source))
def run(a):
    out={}
    for ref in (True,False):
        for stock,tool in ((False,False),(True,False),(False,True),(True,True)):
            with Client(a.binary.resolve(),reference=ref) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                base=program(stock,tool,False)
                c.apply([dict(command='define_program',program=base)],request_id='uncut')
                source=c.call(dict(command='get_mesh'))['mesh']
                assert volume(source)==48
                if stock:
                    assert len(source['game_attributes']['uv1'])==6
                    assert all(len(set(map(tuple,f)))==4 for f in source['game_attributes']['uv1'].values())
                rev=c.revision
                try:c.apply([dict(command='replace_program',program=program(stock,tool))],request_id='machine')
                except KernelError as e:
                    assert (stock or tool) and 'constant channel per originating face' in str(e) and c.revision==rev,(stock,tool,str(e))
                    assert c.call(dict(command='get_mesh'))['mesh']==source
                    row=dict(rejected=True,reason=str(e),original_restored=True)
                else:
                    assert not (stock or tool)
                    before=check(c,0);c.apply([dict(command='set_parameters',values=dict(tool_x=1))],request_id='relocate')
                    row=dict(baseline=before,relocated=check(c,1))
                out[backend+f'/stock={stock}/tool={tool}']=row
    a.out.write_text(json.dumps(out,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ('binary','out'):p.add_argument('--'+k,type=Path,required=True)
    run(p.parse_args())
