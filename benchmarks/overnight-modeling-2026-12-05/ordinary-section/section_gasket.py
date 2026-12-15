"""Independent section and reusable gasket test on an asymmetric annular housing."""
import argparse
import json
import math
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "plane-trim"))
from trim_oracle import RIM, BORE, B, SX, SY, source_program, target, moments
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client, KernelError

THICKNESS = 3/32
PLANE = dict(origin=[0.,0.,B], normal=[-SX,-SY,1.])

def signed_area(points):
    return sum(x*v-u*y for (x,y),(u,v) in zip(points,points[1:]+points[:1]))*.5

def verify_ring(points, source):
    assert len(points) == len(source)
    expected = [(x,y,B+SX*x+SY*y) for x,y in source]
    for point in points:
        idx = min(range(len(expected)),key=lambda j: math.dist(point,expected[j]))
        assert math.dist(point,expected.pop(idx)) < 1e-12

def check(report):
    region,=report['regions']
    hole,=region['holes']
    verify_ring(region['outer'],RIM)
    verify_ring(hole,BORE)
    profile=region['profile']
    chart,=profile['holes']
    frame=report['frame']
    scale=math.sqrt(1+SX*SX+SY*SY)
    assert math.dist(frame['normal'],[q/scale for q in PLANE['normal']])<2e-14
    for planar,world in [(profile['outer'],region['outer']),(chart['points'],hole)]:
        assert len(planar)==len(world)
        for (x,y),point in zip(planar,world):
            reconstructed=[frame['origin'][k]+x*frame['x'][k]+y*frame['y'][k] for k in range(3)]
            assert math.dist(point,reconstructed)<2e-12
    area=(abs(signed_area(RIM))-abs(signed_area(BORE)))*scale
    chart_area=abs(signed_area(profile['outer']))-abs(signed_area(chart['points']))
    assert abs(chart_area-area)<1e-11
    return profile,area

def make_gasket(profile):
    poly=lambda p: dict(kind='polygon',points=p)
    return dict(version=1,parameters={},steps=[
        dict(name='gasket',action=dict(kind='profile',outer=poly(profile['outer']),
                holes=[dict(name=h['name'],shape=poly(h['points'])) for h in profile['holes']])),
        dict(name='thickness',action=dict(kind='edit',target=target('gasket',1),
                                        operation=dict(kind='extrude_profile',height=THICKNESS)))])

def run(args):
    results={}
    for reference in [True,False]:
        with Client(args.binary,reference=reference) as client:
            backend=client.call(dict(command='capabilities'))['backend']
            client.apply([dict(command='define_program',program=source_program())],request_id='housing')
            rev=client.revision
            if args.legacy:
                try: client.call(dict(command='precise_begin',expected_revision=rev))
                except KernelError as e: assert 'bake program/components' in str(e),e
                else: raise AssertionError('live ordinary program unexpectedly entered precise mode')
                client.apply([dict(command='bake_program')],request_id='bake')
                client.call(dict(command='precise_begin',expected_revision=client.revision))
                query=dict(command='precise_inspect_section',expected_revision=0)
            else: query=dict(command='inspect_section',expected_revision=rev)
            report=client.call(dict(query,target=target('housing',32),plane=PLANE))['report']
            profile,area=check(report)
            if not args.legacy:
                state=client.inspect()
                assert state['revision']==rev and state['program'] is not None
        with Client(args.binary,reference=reference) as gasket:
            gasket.apply([dict(command='define_program',program=make_gasket(profile))],request_id='gasket')
            stats=gasket.inspect()['mesh']
            assert stats['components']==1 and stats['boundary_edges']==0 and stats['euler_characteristic']==0
            expected=area*THICKNESS
            assert abs(stats['signed_volume']-expected)<1e-6,(stats,expected)
            results[backend]=dict(outer=8,holes=1,hole_corners=8,source_faces=len(report['regions'][0]['source_faces']),
                                  physical_plane_area=area,gasket_thickness=THICKNESS,expected_gasket_volume=expected,
                                  actual_gasket_volume=stats['signed_volume'],gasket_topology=stats,legacy_bake_required=args.legacy)
    args.out.write_text(json.dumps(results,indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--legacy',action='store_true')
    run(p.parse_args())
