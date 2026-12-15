"""Lift an independent two-aperture skin from a closed curved housing, then thicken the skin."""
import argparse,copy,json
from pathlib import Path
from fractions import Fraction as F
from curved_two_ports import Client,KernelError,grid,point3,resolved
def run(a):
    rows={}
    for ref in (True,False):
        with Client(a.binary.resolve(),reference=ref) as c:
            p=grid();params=p['steps'][0]['action']['params']
            paint=json.loads(Path('docs/examples/inset-perforated-surface-region/program.json').read_text())['steps'][1:-1]
            paint[-1]['action']['operation']['edit']['rgba']=[.25,-0.,.75,1.]
            p['steps'].extend(paint)
            c.apply([dict(command='define_program',program=p),dict(command='bake_program')],request_id='stock')
            m=c.call(dict(command='get_mesh'))['mesh'];top=resolved(c,'armor.group_top');rev=c.revision
            assert len(top)==26;old={point3(m,v) for i in top for v in m['faces'][str(i)]['vertices']}
            legacy=dict(kind='linear_array',parameters=dict(faces=top,offset=[0,0,.5],count=2))
            try:c.apply([dict(command='operation',operation=legacy,output_prefix='roof')],request_id='array')
            except KernelError as e:
                assert 'no game attribute transfer policy' in str(e),e
                assert c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==m
                reason=str(e)
            else:raise AssertionError('partial linear array accepted')
            if a.new:
                op=dict(kind='copy_face_region',parameters=dict(faces=top,offset=[0,0,.5]))
                c.apply([dict(command='operation',operation=op,output_prefix='cover')],request_id='lift')
                face_ids=resolved(c,'cover.copies')
            else:
                # The prior API requires reauthoring all positions and faces.
                verts=[[float(x),float(y),float(z)+.5] for x,y,z in params['positions'][:24]]
                polygons=[params['faces'][i] for i in params['face_groups']['top']]
                op=dict(kind='indexed_surface',parameters=dict(params=dict(positions=verts,faces=polygons,coordinate_bound=8,max_rounding_error=0,material=13)))
                c.apply([dict(command='operation',operation=op,output_prefix='cover')],request_id='hand-built')
                face_ids=resolved(c,'cover.faces')
            mesh=c.call(dict(command='get_mesh'))['mesh'];stats=c.inspect()['mesh']
            assert len(face_ids)==26 and stats['components']==2 and stats['boundary_edges']==24
            assert stats['euler_characteristic']==-3
            assert {point3(mesh,v) for i in face_ids for v in mesh['faces'][str(i)]['vertices']}=={(x,y,z+F(1,2)) for x,y,z in old}
            assert all(m['faces'][k]==mesh['faces'][k] for k in m['faces'])
            fields_checked=0
            if a.new:
                source_ids={v for fid in top for v in m['faces'][str(fid)]['vertices']}
                by_position={point3(m,v):v for v in source_ids}
                by_corners={tuple(m['faces'][str(fid)]['vertices']):str(fid) for fid in top}
                for fid in face_ids:
                    record=copy.deepcopy(mesh['faces'][str(fid)])
                    record['vertices']=[by_position[(x,y,z-F(1,2))]
                        for x,y,z in (point3(mesh,v) for v in record['vertices'])]
                    source_face=by_corners[tuple(record['vertices'])]
                    assert json.dumps(record,sort_keys=True)==json.dumps(m['faces'][source_face],sort_keys=True)
                    for channel in ('uv1','colors'):
                        assert json.dumps(m['game_attributes'][channel][source_face])==json.dumps(mesh['game_attributes'][channel][str(fid)])
                    fields_checked+=len(record['vertices'])
            else:
                assert all(str(fid) not in mesh['game_attributes']['uv1'] and str(fid) not in mesh['game_attributes']['colors'] for fid in face_ids)
            assert not c.call(dict(command='intersections'))['intersections']
            op=dict(kind='variable_shell',parameters=dict(faces=face_ids,params=dict(thickness=.125,placement='inward',weights=[])))
            c.apply([dict(command='operation',operation=op,output_prefix='skin')],request_id='shell')
            final=c.call(dict(command='get_mesh'))['mesh'];s=c.inspect()['mesh']
            assert s['components']==2 and s['boundary_edges']==0 and s['euler_characteristic']==-4,s
            assert all(m['faces'][k]==final['faces'][k] for k in m['faces'])
            assert not c.call(dict(command='intersections'))['intersections']
            for x in (-1,1):assert c.call(dict(command='ray_cast',origin=[x,0,5],direction=[0,0,-1]))['hit'] is None
            rows[c.call(dict(command='capabilities'))['backend']]=dict(legacy_rejection=reason,copy_faces=26,shared_source_points=24,stock_faces_preserved=len(m['faces']),clearance='1/2 world Z',shell_thickness='1/8 inward',final_components=s['components'],final_euler=s['euler_characteristic'],exact_transferred_corners=fields_checked,final_boundaries=s['boundary_edges'],final_faces=s['faces'],both_sightlines_open=True)
    a.out.write_text(json.dumps(rows,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for k in ('binary','out'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--new',action='store_true');run(p.parse_args())
