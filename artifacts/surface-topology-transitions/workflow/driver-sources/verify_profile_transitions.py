#!/usr/bin/env python3
"""Verify refined receiver profiles, fixed dimensions, recovery and actual GPU parity."""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_connected_bevels import canonical_mesh, refs
from verify_curved_modeling import connectivity
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_quad_profile_graph import prefix
from verify_quad_profile_network import flat_checks, shell_geometry, bend_geometry
from verify_quad_shape_control import bending
from verify_quad_shape_control import previous as topology_checks
from profile_transition_metrics import compare_meshes


def cap_faces(mesh, tapers, upper):
    result = [int(f) for f in tapers if all(
        mesh['vertices'][str(v)][1] >= -1.875 if upper else mesh['vertices'][str(v)][1] <= -2.875
        for v in mesh['faces'][str(f)]['vertices'])]
    assert len(result) == 6
    return result


def fairing_reports(client, mesh, program):
    # This isolated diagnostic session bakes before creating temporary selections.
    # The construction example and recovery sessions remain editable programs.
    tapers = refs(client, 'rib.tapers')
    selections = {name:cap_faces(mesh,tapers,upper) for name,upper in [('upper',True),('lower',False)]}
    client.call(dict(command='apply',request_id='fair-selections',expected_revision=1,commands=[dict(command='bake_program')]+[
        dict(command='set_selection',name=name,selection=dict(entities=[dict(kind='face',id=v) for v in ids]))
        for name,ids in selections.items()]))
    reports = {}
    for name,selected in selections.items():
        params = next(s['action']['operation']['params'] for s in program['steps'] if s['name']=='fair_'+name)
        request = dict(command='character_surface',expected_revision=2,
            request=dict(kind='inspect_subdivision_crease_fair',selection=name,params=params))
        report = client.call(request)['result']['report']
        boundary = set(topology_checks.boundary(mesh,selected))
        interior = {v for f in selected for v in mesh['faces'][str(f)]['vertices']} - boundary
        assert not any(e['crease'] > 0 and set(e['vertices']) & interior for e in mesh['edges'].values())
        initial,scale,samples = bending(mesh,selected)
        assert abs(initial-report['initial_bending']) < 1e-7
        assert report['bending'] < initial and report['converged']
        assert report['max_displacement'] <= params['max_displacement']
        reports[name] = dict(selected=selected,free=sorted(interior),scale=scale,samples=samples,report=report)
    assert client.call(dict(command='get_mesh'))['mesh'] == mesh
    return reports


def flat_subdivision_program(program, last):
    p = prefix(program,last)
    count = next(s['action']['target']['min_count'] for s in program['steps'] if s['name']=='armor')
    p['steps'].append(dict(name='flat_smooth',action=dict(kind='edit',target=dict(
        source=dict(kind='query',query=dict(kind='face_bounds',min=[-100]*3,max=[100]*3,mode='contained')),
        entity_kind='face',min_count=count,max_count=count),operation=dict(kind='subdivide'))))
    return p


def recovery(client, folder, program, baseline):
    final = folder.name == 'subdivision'
    path = folder/'editable.native.json'
    if final:
        client.call(dict(command='save',path=str(path)))
    parameter, spec = next(iter(program['parameters'].items()))
    changed_value = (spec['value']+spec['max'])/2
    request = dict(command='apply',request_id='regenerate',expected_revision=1,
                   commands=[dict(command='set_parameters',values={parameter:changed_value})])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard',token=preview['token']))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(request)
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed) == connectivity(baseline)
    assert sorted(changed['vertices'].values()) != sorted(baseline['vertices'].values())
    rejected = client.call(dict(command='apply',request_id='reject',expected_revision=2,
        commands=[dict(command='set_parameters',values={parameter:spec['max']+1})]),ok=False)
    assert rejected['revision'] == 2
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    invalid = copy.deepcopy(program)
    step = next(s for s in invalid['steps'] if s['name'] == 'network')
    step['action']['operation']['params']['floor_width'] = 100.
    failure = client.call(dict(command='prepare',request_id='invalid-network',expected_revision=2,
        commands=[dict(command='replace_program',program=invalid)]),ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'network'
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo',expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    if not final:
        client.call(dict(command='save',path=str(path)))
    client.call(dict(command='load',expected_revision=4,path=str(path)))
    revision = 1 if final else 4
    value = changed_value if final else spec['value']
    client.call(dict(command='apply',request_id='continue',expected_revision=revision,
        commands=[dict(command='set_parameters',values={parameter:value})]))
    expected = changed if final else baseline
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(expected)
    return dict(private_preview_discard=True, regeneration=True, rejection_atomic=True,
                invalid_network_prepare_atomic=True, undo_redo=True, native_continuation=True,
                native_checkpoint_history='baseline only' if final else 'full undo/redo history'), changed


def run(binary, out, reference, program):
    out.mkdir()
    meshes, exports, reports = {}, {}, {}
    for stage,last in [('source','colors'),('flat_cage','network'),('creased','crisp_rails'),('faired','fair_lower'),('flat_subdivision','fair_lower'),('baseline_flat_subdivision','crisp_rails'),('shell_source','center'),('shell','armor'),('cage','curvature'),('subdivision','finish')]:
        folder = out/stage
        folder.mkdir()
        client = Client(binary,folder,reference,response_timeout=600)
        try:
            capabilities = client.call(dict(command='capabilities'))
            assert (capabilities['backend'] == 'explicit-reference') == reference
            if not reference:
                assert capabilities['adapter']
            if stage == 'baseline_flat_subdivision':
                baseline_program = json.loads((ROOT/'docs/examples/profiled-receiver.jsonl').read_text().splitlines()[1])['commands'][0]['program']
                control = flat_subdivision_program(baseline_program,last)
            elif stage == 'flat_subdivision':
                control = flat_subdivision_program(program,last)
            else:
                control = prefix(program,last)
            request = dict(command='apply',request_id='build',expected_revision=0,
                commands=[dict(command='define_program',program=control)])
            preview = client.call(dict(request,command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit',token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh,stage in ('shell','cage','subdivision'))
            if stage == 'flat_cage':
                reports[stage].update(flat_checks(client,meshes['source'],mesh))
            if stage == 'creased':
                reports[stage]['fairing'] = fairing_reports(client,mesh,program)
            if stage == 'faired':
                before = meshes['creased']
                assert before['faces'] == mesh['faces'] and before['edges'] == mesh['edges']
                assert before['game_attributes'] == mesh['game_attributes']
                free = {v for entry in reports['creased']['fairing'].values() for v in entry['free']}
                protected = {v for e in before['edges'].values() if e['crease'] > 0 for v in e['vertices']}
                for v,p in before['vertices'].items():
                    if int(v) not in free or int(v) in protected:
                        assert p == mesh['vertices'][v]
                    if p != mesh['vertices'][v]:
                        assert math.dist(p,mesh['vertices'][v]) <= .0625
                for name,entry in reports['creased']['fairing'].items():
                    value,_,_ = bending(mesh,entry['selected'],entry['scale'])
                    assert abs(value-entry['report']['bending']) < 1e-7
                    assert value < entry['report']['initial_bending']
                    reports[stage][name] = dict(independent_bending=value,initial_bending=entry['report']['initial_bending'])
            if stage == 'shell_source':
                assert sum(e['crease'] == 1 for e in mesh['edges'].values()) == 124
                reports[stage]['binary_creased_profile_rails'] = sum(e['crease'] == 1 for e in mesh['edges'].values())
            if stage in ('shell','cage'):
                assert sum(e['crease'] == 1 for e in mesh['edges'].values()) == 248
                reports[stage]['propagated_front_back_profile_rails'] = sum(e['crease'] == 1 for e in mesh['edges'].values())
            if stage == 'cage':
                assert connectivity(mesh) == connectivity(meshes['shell'])
                reports[stage]['independent_cylindrical_bend'] = bend_geometry(meshes['shell'],mesh,program)
            if stage == 'shell':
                params = next(s['action']['operation'] for s in program['steps'] if s['name']=='armor')
                reports[stage].update(shell_geometry(meshes['shell_source'],mesh,reports['shell_source'],params['thickness'],params['placement']))
            if stage == 'subdivision':
                inspect_subdivision(meshes['cage'],mesh)
            save(folder/'mesh.json',mesh)
            print(f'{out.name}: {stage} verified',flush=True)
            client.call(dict(command='view',path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb',path=str(folder/'model.glb')))
            exports[stage] = (folder/'model.glb').read_bytes()
            if stage in ('flat_cage','subdivision'):
                reports[stage]['recovery'], regenerated = recovery(client,folder,control,mesh)
                meshes[stage+'_regenerated'] = regenerated
                save(folder/'regenerated.mesh.json',regenerated)
        finally:
            client.close()
    quality = compare_meshes(meshes['baseline_flat_subdivision'],meshes['flat_subdivision'])
    save(out/'surface-comparison.json',quality)
    deformation = next(s['action']['operation']['deformation'] for s in program['steps'] if s['name']=='curvature')
    span = max(p[0] for p in meshes['source']['vertices'].values())-min(p[0] for p in meshes['source']['vertices'].values())
    report = dict(surface_comparison=quality,backend=capabilities['backend'],adapter=capabilities['adapter'],stages=reports,
                  construction_order='planar profiles, creased rails, separate cap fairing, normal shell, rigid orientation, bend, finite subdivision',
                  bend=dict(authored_angle_degrees=deformation['angle_degrees'], length=deformation['length'],
                            covered_source_axis=span, represented_span_degrees=span/deformation['length']*deformation['angle_degrees']),
                  limitations='Bounded planar tree profiles and finite subdivision; no performance or analytic surface claim.')
    save(out/'report.json',report)
    return meshes,exports,report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',required=True,type=Path)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    digest = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    program_path = ROOT/'docs/examples/transition-receiver.jsonl'
    program_text = program_path.read_text()
    (output/'program.jsonl').write_text(program_text)
    program_digest = hashlib.sha256(program_text.encode()).hexdigest()
    requests = [json.loads(line) for line in program_text.splitlines() if line.strip()]
    program = next(r['commands'][0]['program'] for r in requests if r.get('command')=='apply')
    modes = ['reference','gpu'] if args.mode=='both' else [args.mode]
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending = {mode:pool.submit(run,args.binary.resolve(),output/mode,mode=='reference',program) for mode in modes}
        results = {mode:future.result() for mode,future in pending.items()}
    if args.mode == 'both':
        assert results['reference'][0] == results['gpu'][0]
        assert results['reference'][1] == results['gpu'][1]
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest
    assert program_path.read_text() == program_text
    save(output/'summary.json',dict(status='passed',binary_sha256=digest,program_sha256=program_digest,
        mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
        glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
        exact_stage_mesh_and_glb_equality=args.mode=='both',reports={k:v[2] for k,v in results.items()}))
    print(json.dumps(dict(status='passed',output=str(output))))


if __name__ == '__main__':
    main()
