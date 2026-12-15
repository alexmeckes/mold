#!/usr/bin/env python3
"""Bounded CPU reference modeling trial for a fixed mechanical housing brief."""
import argparse
import hashlib
import json
import math
from datetime import datetime, timezone
from pathlib import Path
from check import Client, ROOT, save
from verify_planar_offset_modeling import audit
from verify_precise_solid_detailing import closed_vertex_fans


def target(step, role, count):
    return dict(source=dict(kind='output', step=step, role=role),entity_kind='face',min_count=count,max_count=count)


def detail(name, role, points, params, exit_role=None, rounded=False):
    operation=dict(operation='rounded_solid_detail' if rounded else 'solid_detail',profile=dict(points=points),params=params)
    if rounded: operation['profile'].update(corner_radius=2,corner_segments=3)
    if exit_role: operation['exit']=target('housing',exit_role,1)
    return dict(name=name,target=target('housing',role,2 if role=='floor' else 1),operation=operation)


def features():
    result=[dict(name='housing',operation=dict(operation='profile_solid',profile=dict(detail_roles=True,outer=[[0,0],[120,0],[120,80],[0,80]],holes=[],material=3,shading='flat'),params=dict(kind='hollow',wall=3,floor=3,stations=[dict(height=z,offset=0) for z in [0,10,25,35]]))),dict(name='rim',target=target('housing','rim.ring_0',4),operation=dict(operation='rim_chamfer',params=dict(width=.75,boundary='outer')))]
    result.append(detail('front_vent','outer_walls.station_2.segment_0',[[20,0,13],[100,0,13],[100,0,21],[20,0,21]],dict(kind='through',rim_radius=.4,segments=2),'inner_walls.station_2.segment_0',True))
    result.append(detail('rear_vent','outer_walls.station_2.segment_2',[[100,80,13],[20,80,13],[20,80,21],[100,80,21]],dict(kind='through',rim_radius=.4,segments=2),'inner_walls.station_2.segment_2',True))
    result.append(detail('connector','outer_walls.station_2.segment_1',[[120,30,14],[120,50,14],[120,50,22],[120,30,22]],dict(kind='through',chamfer=.4),'inner_walls.station_2.segment_1'))
    result.append(detail('label','outer_walls.station_3.segment_0',[[20,0,28],[100,0,28],[100,0,32],[20,0,32]],dict(kind='pocket',depth=.7,chamfer=.2)))
    result.append(detail('mounting_pad','floor',[[10,10,3],[18,10,3],[18,18,3],[10,18,3]],dict(kind='pad',height=5,chamfer=.5)))
    return result


def feature_witnesses(mesh):
    """Check authored dimensions against actual coordinates, independently of roles."""
    vertices=list(mesh['vertices'].values())
    expected={}
    for name,y in [('front_vent_exit',3),('rear_vent_exit',77)]:
        ring=[]
        for x,z,start in [(22,15,math.pi),(98,15,1.5*math.pi),(98,19,0),(22,19,.5*math.pi)]:
            ring += [[x+2*math.cos(start+k*math.pi/6),y,z+2*math.sin(start+k*math.pi/6)] for k in range(4)]
        expected[name]=ring
    expected['connector_exit']=[[117,y,z] for y,z in [(30,14),(50,14),(50,22),(30,22)]]
    expected['label_floor']=[[x,.7,z] for x,z in [(20,28),(100,28),(100,32),(20,32)]]
    expected['mounting_pad_top']=[[x,y,8] for x,y in [(10.5,10.5),(17.5,10.5),(17.5,17.5),(10.5,17.5)]]
    expected['cavity_floor']=[[x,y,3] for x,y in [(3,3),(117,3),(117,77),(3,77)]]
    errors={name:max(min(max(abs(a-b) for a,b in zip(p,q)) for q in vertices) for p in points) for name,points in expected.items()}
    assert all(error<=2e-6 for error in errors.values()),errors
    return dict(expected_points=expected,max_error_per_feature=errors,tolerance=2e-6)


def export_and_check(client,out,report,mesh,revision,max_world_error=2e-6,visual_only=False):
    state=json.loads((out/'housing.precise.json').read_text())
    outputs=state['payload']['content']['outputs']
    report['role_counts']={k:len(v['entities']) for k,v in outputs.items()}
    report['feature_witnesses']=feature_witnesses(mesh)
    export_targets=[target(name.removesuffix('.faces'),'faces',len(selection['entities'])) for name,selection in outputs.items() if name.endswith('.faces') and selection['entities']]
    report['visual_only_export' if visual_only else 'export']=client.call(dict(command='precise_export_glb',expected_revision=revision,path=str(out/'housing.glb'),target=dict(source=dict(kind='union',targets=export_targets),entity_kind='face',min_count=len(mesh['faces']),max_count=len(mesh['faces'])),placement=[0,0,0],max_world_error=max_world_error))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path)
    parser.add_argument('--visual-export',action='store_true',help='With --resume, export a visual diagnostic at 1e-5; original frozen 2e-6 acceptance stays failed')
    parser.add_argument('--resume',type=Path,help='Resume export/reopen from a trial checkpoint without rebuilding geometry')
    args=parser.parse_args()
    out=(args.resume or args.out or ROOT/'artifacts/local'/('asset-trial-mechanical-'+datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))).resolve()
    if not args.resume: out.mkdir(parents=True,exist_ok=False)
    if args.resume:
        report=json.loads((out/'report.json').read_text())
        if args.visual_export:
            report['original_export_failure']=report.pop('failure',None)
            report['workarounds'].append('Visual-only GLB uses explicit 1e-5 export tolerance; original frozen 2e-6 export gate remains failed')
        else:
            report.setdefault('harness_failures',[]).append(report.pop('failure',None))
            report['workarounds'].append('Corrected trial checkpoint parsing to payload.content and resumed saved asset; no geometry changed or rerun')
        recovery=out/('visual-export' if args.visual_export else 'export-reopen')
        recovery.mkdir(exist_ok=False)
        client=Client(ROOT/'target/release/mesh-cli',recovery,True,recording_mode='jsonl',response_timeout=120)
        try:
            client.call(dict(command='precise_begin',expected_revision=0))
            client.call(dict(command='precise_load',expected_revision=0,path=str(out/'housing.precise.json')))
            reopened=client.call(dict(command='precise_get_mesh'))
            mesh=json.loads((out/'mesh.json').read_text())
            assert mesh==reopened['mesh'],'native reopen changed mesh'
            report['native_reopen_mesh_exact']=True
            export_and_check(client,out,report,mesh,reopened['revision'],max_world_error=1e-5 if args.visual_export else 2e-6,visual_only=args.visual_export)
            report['status']='partial-export-gate-failed' if args.visual_export else 'passed'
        except Exception as exc:
            report['status']='blocked'
            report['failure']=str(exc)
            if client.records and not client.records[-1]['response']['ok']:
                report['rejected_edits'].append(client.records[-1])
        finally:
            client.close()
            save(out/'report.json',report)
            print(json.dumps(dict(out=str(out),status=report['status'],failure=report.get('failure'))))
        return
    brief=json.loads((ROOT/'docs/examples/asset-trials/mechanical/brief.json').read_text())
    save(out/'brief.json',brief)
    binary=ROOT/'target/release/mesh-cli'
    report=dict(status='running',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),executor='CPU reference',rejected_edits=[],workarounds=[],brief=brief)
    client=Client(binary,out,True,recording_mode='jsonl',response_timeout=120)
    try:
        report['capabilities']=client.call(dict(command='capabilities'))
        for op in ['precise_profile_solid','precise_rim_chamfer','precise_solid_detail','precise_rounded_solid_detail']:
            client.call(dict(command='describe_operation',operation=op))
        for command in ['precise_apply','precise_save','precise_load','precise_export_glb']:
            client.call(dict(command='describe_command',command_name=command))
        client.call(dict(command='schema'))
        client.call(dict(command='precise_begin',expected_revision=0))
        command=dict(command='precise_apply',request_id='mechanical-fixed-brief',expected_revision=0,commands=[dict(command='precise_feature_stack',action=dict(action='define',features=features()))])
        save(out/'model-request.json',command)
        client.call(command)
        report['successful_features']=[f['name'] for f in features()]
        mesh_result=client.call(dict(command='precise_get_mesh'))
        save(out/'mesh-response.json',mesh_result)
        mesh=mesh_result['mesh']
        save(out/'mesh.json',mesh)
        geometry=audit(mesh)
        closed_vertex_fans(mesh)
        points=list(mesh['vertices'].values())
        bounds=[[min(p[i] for p in points) for i in range(3)],[max(p[i] for p in points) for i in range(3)]]
        assert bounds==brief['outer_bounds'],bounds
        assert geometry['components']==1 and geometry['boundary_edges']==0,geometry
        report['geometry']=geometry
        report['bounds']=bounds
        client.call(dict(command='precise_save',path=str(out/'housing.precise.json')))
        client.call(dict(command='precise_load',expected_revision=1,path=str(out/'housing.precise.json')))
        reopened=client.call(dict(command='precise_get_mesh'))['mesh']
        assert mesh==reopened,'native reopen changed mesh'
        report['native_reopen_mesh_exact']=True
        export_and_check(client,out,report,mesh,1)
        report['status']='passed'
    except Exception as exc:
        report['status']='blocked'
        report['failure']=str(exc)
        if client.records and not client.records[-1]['response']['ok']:
            report['rejected_edits'].append(client.records[-1])
    finally:
        client.close()
        save(out/'report.json',report)
        print(json.dumps(dict(out=str(out),status=report['status'],failure=report.get('failure'))))


if __name__=='__main__': main()
