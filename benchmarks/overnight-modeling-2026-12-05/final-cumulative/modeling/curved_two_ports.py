"""Lift a warped armor panel around two independently named through-openings."""
import argparse,json,sys
from pathlib import Path
from fractions import Fraction as F
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError
from parting_kerf import point3,triangles,cross,dot
def grid():
    xyz=[(x-2.5,y-1.5) for y in range(4) for x in range(6)]
    pos=[[x,y,x*y/8] for x,y in xyz]+[[x,y,-2] for x,y in xyz]
    faces=[];top=[];boundary={}
    for y in range(3):
        for x in range(5):
            if y==1 and x in (1,3):continue
            i=y*6+x;r=[i,i+1,i+7,i+6]
            top.extend((len(faces),len(faces)+1));faces.extend([[r[0],r[1],r[2]],[r[0],r[2],r[3]],[v+24 for v in reversed(r)]])
            for a,b in zip(r,r[1:]+r[:1]):
                if (b,a) in boundary:del boundary[b,a]
                else:boundary[a,b]=True
    assert len(boundary)==24 and len(top)==26
    for a,b in boundary:faces.append([b,a,a+24,b+24])
    return dict(version=1,parameters={},steps=[dict(name='armor',action=dict(kind='indexed_surface',params=dict(
        positions=pos,faces=faces,face_groups=dict(top=top),coordinate_bound=8,max_rounding_error=0,material=13)))])
def volume(m):return sum(dot(a,cross(b,c)) for k in m['faces'] for a,b,c in triangles(m,k))/6
def resolved(c,k):return [r['entity']['id'] for r in c.call(dict(command='resolve',name=k))['references']]
def run(a):
    rows={}
    for ref in [True,False]:
        with Client(a.binary.resolve(),reference=ref) as c:
            backend=c.call(dict(command='capabilities'))['backend']
            c.apply([dict(command='define_program',program=grid()),dict(command='bake_program')],request_id='armor')
            src=c.call(dict(command='get_mesh'))['mesh'];rev=c.revision
            start=volume(src);top=resolved(c,'armor.group_top');assert len(top)==26
            incidence={}
            for k in top:
                vs=src['faces'][str(k)]['vertices']
                for u,v in zip(vs,vs[1:]+vs[:1]):
                    key=tuple(sorted((u,v)));incidence[key]=incidence.get(key,0)+1
            holes={}
            for name,xc in [('sensor',-1),('coolant',1)]:
                holes[name]=[]
                for k,e in src['edges'].items():
                    u,v=e['vertices'];pts=[point3(src,i) for i in (u,v)]
                    if incidence.get(tuple(sorted((u,v))))==1 and all(abs(p[0]-xc)<=F(1,2) and abs(p[1])<=F(1,2) for p in pts):
                        holes[name].append(int(k))
                assert len(holes[name])==4
            frame=dict(direction=[0,0,1],offset=[0,0,.5],scale=[1,1],twist_degrees=0,segments=1,pivot=[0,0,0],tangent=[1,0,0])
            def ray(origin,direction):
                return c.call(dict(command='ray_cast',origin=origin,direction=direction))['hit']
            old_hit=ray([0,0,3],[0,0,-1]);assert old_hit is not None
            for x in [-1,1]:assert ray([x,0,3],[0,0,-1]) is None
            row=dict(source_volume=str(start),source_top_triangles=len(top),named_edges={n:len(v) for n,v in holes.items()})
            controls=[('legacy',dict(kind='extrude_curved_region',parameters=dict(faces=top,params=frame)))]
            if a.new:
                for mode,named in [('missing',{'sensor':holes['sensor']}),('misowned',{'sensor':holes['sensor'],'coolant':holes['sensor']}),('both',holes)]:
                    controls.append((mode,dict(kind='extrude_perforated_region',parameters=dict(faces=top,holes=[dict(name=n,edges=v) for n,v in named.items()],params=frame))))
            for mode,op in controls:
                try:c.apply([dict(command='operation',operation=op,output_prefix='lift')],request_id=mode)
                except KernelError as e:
                    assert mode!='both' and c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==src,(mode,e)
                    if mode=='legacy':assert 'disk' in str(e),e
                    row[mode]=str(e);continue
                assert mode=='both'
                mesh=c.call(dict(command='get_mesh'))['mesh'];end=volume(mesh)
                assert end-start==F(13,2),(start,end)
                stats=c.inspect()['mesh'];assert stats['components']==1 and stats['boundary_edges']==0 and stats['euler_characteristic']==-2
                assert F(ray([0,0,3],[0,0,-1])['point'][2])-F(old_hit['point'][2])==F(1,2)
                for n,x in [('sensor',-1),('coolant',1)]:
                    assert ray([x,0,3],[0,0,-1]) is None
                    d=1 if x<0 else -1;hit=ray([x,0,.25],[d,0,0]);assert hit['point']==[x+d/2,0,.25],hit
                    ids=resolved(c,'lift.hole_walls.'+n);assert len(ids)==4 and hit['face'] in ids
                outer=ray([3,0,.25],[-1,0,0]);assert outer['face'] in resolved(c,'lift.outer_walls')
                row.update(result_volume=str(end),volume_gain=str(end-start),both_named_walls_hit=True,both_apertures_open=True,outer_wall_hit=True)
            rows[backend]=row
    a.out.write_text(json.dumps(rows,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ['binary','out']:p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--new',action='store_true')
    run(p.parse_args())
