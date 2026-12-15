"""Verify two section regions against a moving protected box in private and published geometry."""
import argparse
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
import sys
import tempfile
from section_gasket import PLANE, check, signed_area
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "plane-trim"))
from trim_oracle import source_program,target,B,SX,SY
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError

def program():
    p=source_program()
    p['parameters']={'lateral':dict(value=0.,min=0.,max=1.)}
    other=next(s['action'] for s in p['steps'] if s['name']=='other')
    for v in other['params']['positions']:
        v[0]=dict(parameter='lateral',offset=v[0])
    return p

def verify(report,offset):
    hole,=[r for r in report['regions'] if r['holes']]
    _,housing_area=check(dict(frame=report['frame'],regions=[hole]))
    box,=[r for r in report['regions'] if not r['holes']]
    assert len(report['regions'])==2 and len(box['outer'])==4 and len(box['source_faces'])==4
    corners=[(x+offset,y,B+SX*(x+offset)+SY*y) for x in [3.75,4.25] for y in [-.25,.25]]
    for actual in box['outer']:
        i=min(range(len(corners)),key=lambda k:math.dist(corners[k],actual))
        assert math.dist(corners.pop(i),actual)<1e-12
    a=abs(signed_area(box['profile']['outer']))
    expected=.25*math.sqrt(1+SX*SX+SY*SY)
    assert abs(a-expected)<1e-12
    # The fixture's world XY vertices are dyadic. Compare their projected
    # footprint exactly across the translation; local frame coordinates are f64.
    def xy_area(ring):
        xy=[(Fraction(x),Fraction(y)) for x,y,_ in ring]
        return abs(sum(x*v-y*u for (x,y),(u,v) in zip(xy,xy[1:]+xy[:1])))/2
    box_xy=xy_area(box['outer'])
    assert box_xy==Fraction(1,4)
    area_xy=xy_area(hole['outer'])-sum(map(xy_area,hole['holes']))+box_xy
    return area_xy, housing_area+a

def run(args):
    results={}
    t=dict(source=dict(kind='union',targets=[target('housing',32),target('other',6)]),
           entity_kind='face',min_count=38,max_count=38)
    for ref in (True,False):
        with Client(args.binary,reference=ref) as c,tempfile.TemporaryDirectory(dir=args.out.parent) as tmp:
            backend=c.call(dict(command='capabilities'))['backend']
            c.apply([dict(command='define_program',program=program())],request_id='two-regions')
            rev=c.revision
            mesh=c.call(dict(command='get_mesh'))['mesh']
            ctl=[dict(command='set_parameters',values=dict(lateral=.75))]
            token=c.prepare(ctl,request_id='placed-box',detail='compact')
            if args.source_only:
                token.commit()
                after=c.call(dict(command='get_mesh'))['mesh']
                boxes=lambda m: sorted(p for p in m['vertices'].values() if p[0]>=3)
                assert len(boxes(mesh))==len(boxes(after))==8
                assert [[x+.75,y,z] for x,y,z in boxes(mesh)]==boxes(after)
                results[backend]=dict(source_constructed=True,placement_verified=True)
                continue
            q=dict(command='inspect_section',expected_revision=rev,plane=PLANE,target=t)
            pub=lambda:c.call(q)
            priv=lambda:c.call(dict(q,token=token.token))
            file=Path(tmp)/'session.native.json'
            def snapshot():
                c.call(dict(command='save',path=str(file)))
                return hashlib.sha256(file.read_bytes()).hexdigest()
            before=snapshot()
            old=pub();after=priv()
            assert old['entity_scope']=='published' and after['entity_scope']=='unpublished_candidate'
            assert after['token']==token.token and old.get('token') is None
            a0=verify(old['report'],0.);a1=verify(after['report'],.75)
            assert a0[0]==a1[0]
            old_ids={i for r in old['report']['regions'] for i in r['source_faces']}
            preview_ids={i for r in after['report']['regions'] for i in r['source_faces']}
            assert old_ids.isdisjoint(preview_ids) and len(old_ids)==len(preview_ids)==20
            bad=dict(q,expected_revision=rev-1,token=token.token)
            try:c.call(bad)
            except KernelError:pass
            else:raise AssertionError('stale revision accepted')
            assert priv()==after and pub()==old and before==snapshot()
            assert c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==mesh
            token.commit()
            current=c.call(dict(q,expected_revision=c.revision))
            assert current['report']==after['report']
            results[backend]=dict(regions=2,contributing_face_count=len(old_ids),section_area=a0[1],
                                  preview_section_area=a1[1],exact_projected_area=str(a0[0]),
                                  box_lateral_shift=.75,native_identical_across_queries=True,preview_matches_commit=True)
    args.out.write_text(json.dumps(results,indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--source-only',action='store_true')
    run(p.parse_args())
