#!/usr/bin/env python3
"""Verify coupled building regeneration, sloped support and native clearance."""
import argparse
import hashlib
import json
import re
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from environment_site import recipe, move_tree, tree_pairs, door_pairs, ground
from verify_core_primitive_composition import build
from verify_environment_cottage import (opened, placed_snapshot, write_view, segment_hits,
                                        glb_check, rotate)
from verify_planar_offset_modeling import audit

CASES = json.loads((ROOT/'docs/examples/environment-building/controls.json').read_text())
POSITION_TOLERANCE = 2e-4  # Fixed before running; covers distant f32 source staging.
TREE_CANDIDATES = [(4.8,3.8), (5.8,4.5), (6.4,4.8)]


def inspect_clearance(client, assembly, pairs):
    return client.call(dict(command='inspect_assembly_clearance', assembly=assembly,
                           params=dict(pairs=pairs)))['report']


def place_tree(client, spec):
    attempts = []
    for x,y in TREE_CANDIDATES:
        assembly = move_tree(spec,x,y)
        report = inspect_clearance(client,assembly,tree_pairs(assembly))
        attempts.append(dict(base=[x,y,ground(spec['controls'],x,y)],report=report))
        if report['all_clear']:
            return assembly, attempts
    raise AssertionError('No authored tree placement clears the building; diagnostics retained in protocol')


def placed_points(resolved, instance):
    frame = instance['frame']
    return [[a+b for a,b in zip(rotate(frame['rotation'],p),frame['translation'])]
            for p in resolved['parts'][instance['part']]['mesh']['vertices'].values()]


def geometry_checks(spec, resolved, views):
    c = spec['controls']
    w,d,h,pitch = (c[k] for k in ('width','depth','wall_height','roof_pitch'))
    floor = (c['floor_elevation'] if c['floor_elevation'] is not None else
             abs(c['ground_dx'])*(w+.25)/2+abs(c['ground_dy'])*(d+.25)/2+.24)
    foundation = resolved['parts']['cottage_foundation']['mesh']
    expected = [[x,y,z] for x,y in [(-(w+.25)/2,-(d+.25)/2),((w+.25)/2,-(d+.25)/2),
                                    ((w+.25)/2,(d+.25)/2),(-(w+.25)/2,(d+.25)/2)]
                for z in [ground(c,x,y),floor]]
    actual = list(foundation['vertices'].values())
    assert len(actual) == 8
    worst = 0.
    for p in expected:
        error,index = min((max(abs(a-b) for a,b in zip(p,q)),i) for i,q in enumerate(actual))
        worst=max(worst,error);actual.pop(index)
    assert worst < POSITION_TOLERANCE, worst
    assert abs(audit(foundation)['signed_volume']-(w+.25)*(d+.25)*floor) < .001
    # Roof slope centerlines at the ridge/eave come from the resolved meshes,
    # independently of the recipe's metadata about roof dimensions.
    roof_error = 0.
    for instance in resolved['instances']:
        if instance['part'] != 'cottage_roof_slope':
            continue
        vertices = resolved['parts'][instance['part']]['mesh']['vertices'].values()
        for x in [min(p[0] for p in vertices),max(p[0] for p in vertices)]:
            p=[a+b for a,b in zip(rotate(instance['frame']['rotation'],[x,0,0]),instance['frame']['translation'])]
            roof_error=max(roof_error,abs(p[2]-(floor+h+w/2*pitch-abs(p[0])*pitch)))
    assert roof_error < POSITION_TOLERANCE,roof_error
    parts={name:audit(part['mesh']) for name,part in resolved['parts'].items()}
    assert all(p['boundary_edges']==0 and p['signed_volume']>0 for p in parts.values())
    probes=[]
    for x in [-.4,0,.4]:
        for fraction in [.15,.5,.85]:
            z=floor+fraction*h*(1.96/2.76)
            a,b=[x,-d/2-.4,z],[x,-d/2+.4,z]
            closed=segment_hits(views['closed'],a,b)
            opened_hits=segment_hits(views['open'],a,b)
            assert closed==['cottage_door'] and not opened_hits,(a,closed,opened_hits)
            probes.append(dict(start=a,end=b,closed=closed,open=opened_hits))
    # Only the wall shell is checked here; window panes/frames intentionally fill
    # the openings. Sample each side of the centered mullion.
    shell_names={i['name'] for i in resolved['instances'] if i['part'] in
                 ('cottage_front_lower','cottage_outer_pier','cottage_inner_pier','cottage_front_lintel')}
    window_probes=[]
    for center in [-c['window_spacing']/2,c['window_spacing']/2]:
        for offset in [-.2,.2]:
            a=[center+offset*c['window_width'],-d/2-.4,floor+h*(1.4/2.76)]
            b=[a[0],-d/2+.4,a[2]]
            hits=set(segment_hits(views['closed'],a,b)) & shell_names
            assert not hits,(a,hits)
            window_probes.append(dict(start=a,end=b,wall_hits=sorted(hits)))
    # Every top turf vertex lies on the authored ground plane, measured from the
    # represented staged source after assembly pivot subtraction.
    turf=resolved['parts']['setting_turf_cap']['mesh']
    errors=sorted(abs(p[2]-ground(c,p[0],p[1])) for p in turf['vertices'].values())
    assert errors[7]<POSITION_TOLERANCE,errors[:8]
    assert errors[8]>.02, 'Top-plane check accidentally included a lower ring'
    step_tops=[]
    stair_checks=[]
    for instance in resolved['instances']:
        if not instance['part'].startswith('setting_entry_'):
            continue
        points=placed_points(resolved,instance)
        top=max(p[2] for p in points)
        bottom=min(p[2] for p in points)
        assert len(points)==8
        assert sum(abs(p[2]-top)<POSITION_TOLERANCE for p in points)==4
        assert sum(abs(p[2]-bottom)<POSITION_TOLERANCE for p in points)==4
        ground_low=min(ground(c,p[0],p[1]) for p in points)
        ground_high=max(ground(c,p[0],p[1]) for p in points)
        assert abs(bottom-(ground_low-.03))<POSITION_TOLERANCE
        assert top>ground_high
        assert all(bottom<=ground(c,p[0],p[1])+POSITION_TOLERANCE for p in points)
        step_tops.append(top)
        stair_checks.append(dict(name=instance['name'],top=top,bottom=bottom,
                                 ground_low=ground_low,ground_high=ground_high,
                                 front_y=min(p[1] for p in points)))
    step_tops.sort(reverse=True)
    assert all(0<a-b<=.18+POSITION_TOLERANCE for a,b in zip(step_tops,step_tops[1:]))
    assert abs(step_tops[0]-(floor-.07))<POSITION_TOLERANCE
    last=min(stair_checks,key=lambda s:s['top'])
    final_rise=last['top']-ground(c,0,last['front_y'])
    assert 0<final_rise<=.18+POSITION_TOLERANCE
    return dict(foundation_position_error=worst,foundation_volume=audit(foundation)['signed_volume'],
                roof_centerline_error=roof_error,ground_top_plane_error=errors[7],
                doorway_probes=probes,window_probes=window_probes,step_tops=step_tops,
                stair_checks=stair_checks,last_step_rise=final_rise,
                part_audits=parts,parts=len(parts),instances=len(resolved['instances']),
                triangles=len(views['closed']['triangles']))


def run(binary, folder, reference, specs):
    folder.mkdir()
    client=Client(binary,folder,reference,response_timeout=900,recording_mode='jsonl')
    cases, meshes, exports={}, {}, {}
    try:
        caps=client.call(dict(command='capabilities'))
        assert (caps['backend']=='explicit-reference')==reference
        if not reference: assert caps['adapter']
        client.call(dict(command='describe_command',command_name='inspect_assembly_clearance'))
        client.call(dict(command='schema'))
        revision=0
        previous=None
        for label,spec in specs.items():
            out=folder/label;out.mkdir()
            print(f'{folder.name}: constructing {label}',flush=True)
            request=build(spec['program'],request_id=f'build-{label}',revision=revision,replace=revision!=0)
            preview=client.call(dict(request,command='prepare'))
            if previous is not None:
                assert client.call(dict(command='get_mesh'))['mesh']==previous
            client.call(dict(command='commit',token=preview['token']));revision+=1
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[label]=mesh
            client.call(dict(command='save',path=str(out/'editable.native.json')))
            client.call(dict(command='view',path=str(out/'source-viewer.html')))
            source=json.loads(re.search(r'id="mesh-data">(.*?)</script>',(out/'source-viewer.html').read_text(),re.S).group(1))
            assembly,attempts=place_tree(client,spec)
            views,clearance,glbs={}, {}, {}
            for pose,manifest in [('closed',assembly),('open',opened(assembly))]:
                clearance[pose]=inspect_clearance(client,manifest,door_pairs(manifest))
                assert clearance[pose]['all_clear'],(label,pose,[p for p in clearance[pose]['pairs'] if p['clearance_pass'] is not True])
                resolved=client.call(dict(command='assemble',assembly=manifest))['assembly']
                if pose=='closed': closed=resolved
                views[pose]=placed_snapshot(source,resolved)
                write_view(out/f'{pose}-viewer.html',views[pose],spec['materials'])
                save(out/f'{pose}.assembly.json',manifest)
                client.call(dict(command='export_assembly_glb',assembly=manifest,options=dict(materials=spec['materials']),path=str(out/f'{pose}.glb')))
                glbs[pose]=glb_check(out/f'{pose}.glb',manifest)
                exports[label,pose]=(out/f'{pose}.glb').read_bytes()
            checks=geometry_checks(spec,closed,views)
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            assert client.call(dict(command='inspect'))['revision']==revision
            # Failed diagnostics also leave mesh and revision unchanged.
            rejected=client.call(dict(command='inspect_assembly_clearance',assembly=assembly,
                params=dict(pairs=[dict(first='cottage_door',second='missing-instance',minimum_clearance=.1)])),ok=False)
            assert rejected['revision']==revision
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            if previous is not None:
                client.call(dict(command='undo',expected_revision=revision));revision+=1
                assert client.call(dict(command='get_mesh'))['mesh']==previous
                client.call(dict(command='redo',expected_revision=revision));revision+=1
                assert client.call(dict(command='get_mesh'))['mesh']==mesh
            client.call(dict(command='load',expected_revision=revision,path=str(out/'editable.native.json')))
            revision=client.call(dict(command='inspect'))['revision']
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            assert client.call(dict(command='assemble',assembly=assembly))['assembly']==closed
            save(out/'recipe.json',dict(spec,assembly=assembly))
            report=dict(controls=spec['controls'],checks=checks,tree_attempts=attempts,door_clearance=clearance,
                        glb=glbs,read_only=True,native_reopen=True,private_preview_commit=True,replay=True,
                        undo_redo=previous is not None)
            save(out/'report.json',report);cases[label]=report;previous=mesh
            print(f'{folder.name}: {label} passed',flush=True)
        return dict(backend=caps['backend'],adapter=caps.get('adapter'),cases=cases),meshes,exports
    finally:
        client.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    args=parser.parse_args()
    output=fresh_output(args.out)
    binary_hash=hashlib.sha256(args.binary.read_bytes()).hexdigest()
    source_hashes={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest()
                   for p in [Path(__file__).resolve(),ROOT/'scripts/environment_building.py',
                             ROOT/'scripts/environment_site.py',ROOT/'docs/examples/environment-building/controls.json']}
    specs={name:recipe(c) for name,c in CASES.items()}
    save(output/'authored-controls.json',CASES)
    for name,spec in specs.items():save(output/f'{name}.recipe.json',spec)
    results,meshes,exports={},{},{}
    modes=['reference','gpu'] if args.mode=='both' else [args.mode]
    # Independent sessions and output directories; each session's revisions and
    # dependent requests remain sequential.
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending={mode:pool.submit(run,args.binary,output/mode,mode=='reference',specs) for mode in modes}
        for mode in modes:
            results[mode],meshes[mode],exports[mode]=pending[mode].result()
    if args.mode=='both':
        assert meshes['reference']==meshes['gpu']
        assert exports['reference']==exports['gpu']
        for case in CASES:
            assert results['reference']['cases'][case]==results['gpu']['cases'][case]
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest()==binary_hash,'Binary changed during verification'
    summary=dict(status='passed',executors=results,exact_cpu_gpu_agreement=args.mode=='both',
                 binary_sha256=binary_hash,source_sha256=source_hashes,
                 clearance_executor='cpu_diagnostic even when construction uses Metal',
                 position_tolerance=POSITION_TOLERANCE,
                 scope='Coupled rectangular cottage and planar sloped site; bounded placement diagnostics, not a collision-free whole world or continuous door sweep')
    save(output/'summary.json',summary)
    mode='gpu' if 'gpu' in results else 'reference'
    links=''.join(f'<button onclick="view.src=\'{mode}/{case}/{pose}-viewer.html\'">{case.title()} · {pose}</button>' for case in CASES for pose in ['closed','open'])
    (output/'viewer.html').write_text('''<!doctype html><html><meta charset="utf-8"><title>Coupled building controls</title>
<style>body{margin:0;background:#10171e;color:#dbe7ee;font:13px system-ui}nav{padding:10px;display:flex;gap:6px;flex-wrap:wrap}button{color:inherit;background:#233641;border:1px solid #405663;border-radius:5px;padding:8px;cursor:pointer}iframe{border:0;width:100%;height:calc(100vh - 85px)}</style><nav>'''+links+f'''</nav><iframe id="view" title="Building variants" src="{mode}/sloped/closed-viewer.html"></iframe></html>''')
    print(json.dumps(dict(status='passed',output=str(output))),flush=True)


if __name__=='__main__':main()
