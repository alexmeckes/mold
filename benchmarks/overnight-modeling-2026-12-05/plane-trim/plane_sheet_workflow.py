"""A cap must clear nearby geometry both before and after rounding to the published mesh."""
import argparse,json,sys
from pathlib import Path
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError

WALL=[(-1.25,-.125),(-.75,-.125),(-1.,.125)]
BORE=[(-.125,-.125),(.125,-.125),(0.,.125)]

def run(args):
    reports={}
    fixture=json.loads(args.program.read_bytes())
    assert fixture['steps'][-1]['action']['operation']['kind']=='plane_trim'
    params=dict(plane=dict(origin=[0,0,1],normal=[-.125,-.0625,1]),keep='negative',cap=True,material=9,max_rounding_error=1e-7)
    for ref in (True,False):
        for case,outline,shifts,fails in [('buried-in-ideal-cap',WALL,[0.]*3,True),
                ('one-f32-ulp-below',WALL,[-2**-24]*3,False),('one-f32-ulp-above',WALL,[2**-24]*3,False),
                ('inside-open-bore',BORE,[0.]*3,False),('crossing',WALL,[-1/64,1/64,0],True)]:
            points=[[x,y,1+x/8+y/16+dz] for (x,y),dz in zip(outline,shifts)]
            program=dict(fixture,steps=[*fixture['steps'][:-1],dict(name='sheet',action=dict(kind='indexed_surface',params=dict(
                        positions=points,faces=[[0,1,2]],material=59,coordinate_bound=8,max_rounding_error=0)))])
            with Client(args.binary,reference=ref) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                c.apply([dict(command='define_program',program=program)],request_id='housing-and-sheet')
                c.apply([dict(command='bake_program')],request_id='freeze')
                before=c.call(dict(command='get_mesh'))['mesh']
                rev=c.revision
                face,=[k for k,f in before['faces'].items() if f['material']==59]
                if args.source_only:
                    reports[backend+'/'+case]=dict(source_revision=rev,independent_sheet_positions=points)
                    continue
                request=dict(command='apply_to_target',target=fixture['steps'][-1]['action']['target'],
                             operation=dict(kind='plane_trim',params=params),output_prefix='cut')
                if fails:
                    try: c.apply([request],request_id='cut')
                    except KernelError as e:
                        diagnostic=str(e)
                        assert 'contact' in diagnostic.lower() or 'intersect' in diagnostic.lower(),diagnostic
                    else: raise AssertionError((backend,case,'expected contact'))
                    assert c.call(dict(command='get_mesh'))['mesh']==before
                    assert c.revision==rev
                else:
                    c.apply([request],request_id='cut')
                    after=c.call(dict(command='get_mesh'))['mesh']
                    assert after['faces'][face]==before['faces'][face]
                    for v in before['faces'][face]['vertices']:
                        assert after['vertices'][str(v)]==before['vertices'][str(v)]
                    diagnostic=None
                reports[backend+'/'+case]=dict(rejected=fails,diagnostic=diagnostic,protected_vertices=points)
    args.out.write_text(json.dumps(reports,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--program',type=Path,default=Path('docs/examples/plane-trim/program.json'))
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--source-only',action='store_true')
    run(p.parse_args())
