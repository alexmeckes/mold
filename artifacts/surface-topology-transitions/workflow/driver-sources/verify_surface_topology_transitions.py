#!/usr/bin/env python3
"""Fresh same-panel surface-topology acceptance; immutable finished baseline CLI.

Never writes retained authored-path evidence. Every run uses a fresh ignored
artifacts/local directory. GPU execution never falls back to reference.
"""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_modeling_composition import load_program
from verify_quad_profile_graph import prefix
from verify_connected_bevels import canonical_mesh, refs
from verify_authored_path_finishing import (build, capabilities, export_mesh,
    inspect_stage)
from verify_surface_profiles import native_payload
from verify_authored_surface_paths import resolved_params
from surface_topology_transition_oracles import (frozen_targets, measure_frozen, compare_frozen,
    pole_distribution, exact_retained_fields, measured_boundary_angles, shoulder_spacing_witnesses,
    combined_source_preservation, bounded_source_references)

BASELINE_SHA='dc69f1cd424c909060bda385a60e48916e3462b8e6ff233fd5702038a0c2f903'
BASELINE=ROOT/'artifacts/local/authored-finishing-cli-snapshot-20261025-d/mesh-cli'
OPERATIONS=['generated_pole_patch','controlled_shoulder_transition','tangent_junction_patch']


def evaluate(binary, folder, reference, program, stage, closed=False):
    folder.mkdir()
    client=Client(binary,folder,reference,response_timeout=600)
    try:
        executor=capabilities(client,reference)
        mesh=build(client,program,stage)
        report=inspect_stage(client,mesh,closed)
        report['executor']=executor
        if stage in ('cage','junction_shoulder_patch'):
            names=[f'{part}.{role}' for part in ('border','cage') for role in ('floor','floor_collar','walls','shoulder_collar')]
            names+=['cage.caps']
            if stage=='junction_shoulder_patch':
                names+=['pole_patch.patch','junction_shoulder_patch.patch','shoulder_transition.shoulders',
                    'shoulder_transition.edges.first','shoulder_transition.edges.second',
                    'shoulder_transition.vertices.row_1','shoulder_transition.vertices.row_2',
                    'shoulder_transition.vertices.poles_3','shoulder_transition.vertices.poles_5']
            report['semantic_roles']={name:refs(client,name) for name in names}
        data=export_mesh(client,folder,'model',mesh)
        if stage in ('cage','junction_shoulder_patch','smooth','subdivision'):
            client.call(dict(command='view',path=str(folder/'viewer.html')))
        return mesh,data,report
    finally:client.close()


def subdivided(program,cage_stage,count):
    recipe=prefix(program,cage_stage)
    step=copy.deepcopy(next(s for s in program['steps'] if s['name']=='subdivision'))
    step['action']['target'].update(min_count=count,max_count=count)
    recipe['steps'].append(step)
    return recipe


def recovery(binary,folder,reference,program,cage_stage,baseline,expected_smooth):
    folder.mkdir()
    client=Client(binary,folder,reference,response_timeout=600)
    try:
        capabilities(client,reference)
        assert build(client,program,cage_stage)==baseline
        original=folder/'authoring.native.json'
        client.call(dict(command='save',path=str(original)))
        # Select explicit new controls while preserving the physical source and
        # dimensional targets. Layout integers remain static recipe controls.
        changed=copy.deepcopy(prefix(program,cage_stage))
        changed['parameters']['shoulder_inner_fraction']['value']=.3125
        changed['parameters']['shoulder_outer_fraction']['value']=.6875
        request=dict(command='apply',request_id='edit-transition-spacing',expected_revision=1,
            commands=[dict(command='set_parameters',values=dict(shoulder_inner_fraction=.3125,shoulder_outer_fraction=.6875))])
        prepared=client.call(dict(request,command='prepare'))
        assert client.call(dict(command='get_mesh'))['mesh']==baseline
        client.call(dict(command='discard',token=prepared['token']))
        client.call(request)
        assert client.call(request)['receipt']['replayed']
        result=client.call(dict(command='get_mesh'))['mesh']
        assert canonical_mesh(result)!=canonical_mesh(baseline)
        changed_export=export_mesh(client,folder,'changed-authoring',result)
        row_names=['shoulder_transition.shoulders','shoulder_transition.edges.first','shoulder_transition.edges.second',
            'shoulder_transition.vertices.row_1','shoulder_transition.vertices.row_2',
                    'shoulder_transition.vertices.poles_3','shoulder_transition.vertices.poles_5']
        changed_rows=shoulder_spacing_witnesses(result,{name:refs(client,name) for name in row_names},resolved_params(changed,'shoulder_transition'))
        edited=folder/'changed-authoring.native.json'
        client.call(dict(command='save',path=str(edited)))
        invalid=copy.deepcopy(changed)
        next(s for s in invalid['steps'] if s['name']=='shoulder_transition')['action']['operation']['params']['spacing']=[.75,.25]
        failure=client.call(dict(command='apply',request_id='reject-transition-spacing',expected_revision=2,
            commands=[dict(command='replace_program',program=invalid)]),ok=False)
        assert failure['revision']==2
        rejected=folder/'after-rejection.native.json'
        client.call(dict(command='save',path=str(rejected)))
        before,a=native_payload(edited);after,b=native_payload(rejected)
        assert before==after and b>=a
        client.call(dict(command='undo',expected_revision=2))
        assert client.call(dict(command='get_mesh'))['mesh']==baseline
        client.call(dict(command='redo',expected_revision=3))
        assert client.call(dict(command='get_mesh'))['mesh']==result
        derives={}
        derived_meshes,derived_exports={},{}
        for label,path,cage,recipe in [('baseline',original,baseline,prefix(program,cage_stage)),('changed',edited,result,changed)]:
            revision=client.call(dict(command='inspect'))['revision']
            client.call(dict(command='load',path=str(path),expected_revision=revision))
            assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh'])==canonical_mesh(cage)
            restored=client.call(dict(command='inspect'))
            assert restored['program']['parameters']==recipe['parameters']
            full=copy.deepcopy(program)
            full['parameters']=copy.deepcopy(recipe['parameters'])
            for s in full['steps']:
                match=next((x for x in recipe['steps'] if x['name']==s['name']),None)
                if match:s.update(copy.deepcopy(match))
            client.call(dict(command='apply',request_id='derive-'+label,expected_revision=restored['revision'],
                commands=[dict(command='replace_program',program=full)]))
            derived=client.call(dict(command='get_mesh'))['mesh']
            derives[label]=inspect_stage(client,derived,True)
            if label=='baseline':assert canonical_mesh(derived)==canonical_mesh(expected_smooth),'reopened baseline full derive differs from fresh full recipe'
            derived_meshes[label]=derived
            derived_exports[label]=export_mesh(client,folder,label+'-derived',derived)
            save(folder/(label+'-full-recipe.json'),full)
        report=dict(preview_discard=True,replay=True,undo_redo=True,changed_physical_rows=changed_rows,
            rejected_payload_preserved_except_allocator=True,rejection=failure['diagnostic'],
            native_reopen_and_derive=True,derived=derives,
            native_bytes={p.name:p.stat().st_size for p in (original,edited)})
        save(folder/'report.json',report)
        return result,changed,report,derived_meshes,derived_exports,changed_export
    finally:client.close()


def run(binary,baseline_binary,folder,reference,program,finished,legacy,probe):
    folder.mkdir()
    discovery=folder/'discovery'
    discovery.mkdir()
    client=Client(binary,discovery,reference,response_timeout=600)
    try:
        capabilities(client,reference)
        contracts={}
        for name in OPERATIONS:
            description=client.call(dict(command='describe_operation',operation=name))
            assert description['operation']==name and description['contract']['native_capability']=='surface_topology_transitions_v1'
            contracts[name]=description
        save(discovery/'contracts.json',contracts)
    finally:client.close()
    meshes,exports,reports={},{},{}
    cage_stage=program['steps'][next(i for i,s in enumerate(program['steps']) if s['name']=='shell')-1]['name']
    for label,cli,recipe,stage,closed in [
        ('finished',baseline_binary,finished,'cage',False),
        ('transitioned',binary,program,cage_stage,False),
        ('shell',binary,program,'shell',True),
        ('smooth',binary,program,'smooth',True)]:
        meshes[label],exports[label],reports[label]=evaluate(cli,folder/label,reference,recipe,stage,closed)
        if label in ('finished','transitioned'):assert len(meshes[label]['faces'])<=1024
        print(f'{folder.name}: {label} verified',flush=True)
    import gzip
    with gzip.open(ROOT/'artifacts/authored-path-finishing/workflow/reference/cage/model.mesh.json.gz','rt') as handle:
        assert meshes['finished']==json.load(handle),'unchanged finished recipe differs from retained complete baseline'
    if probe:
        save(folder/'report.json',dict(status='passed',probe_only=True,stages=reports))
        return meshes,exports,reports
    kinds={step.get('action',{}).get('operation',{}).get('kind') for step in program['steps']}
    assert set(OPERATIONS)<=kinds,'full acceptance requires all three new primitives'
    source,_,_=evaluate(baseline_binary,folder/'source',reference,finished,'base')
    import gzip
    with gzip.open(ROOT/'artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz','rt') as handle:
        assert source==json.load(handle),'original source differs from frozen reference'
    legacy_cage,_,_=evaluate(baseline_binary,folder/'legacy-cage',reference,legacy,'cage')
    physical={key for role,ids in reports['finished']['semantic_roles'].items() for key in ids}
    reports['exact_physical_profile_preservation']=exact_retained_fields(meshes['finished'],meshes['transitioned'],physical)
    reports['pole_topology']={name:pole_distribution(meshes['transitioned'],reports['transitioned']['semantic_roles'][name])
        for name in ('pole_patch.patch','junction_shoulder_patch.patch')}
    for report in reports['pole_topology'].values():
        histogram=report['interior_valence_histogram']
        assert histogram.get('3')==2 and histogram.get('5')==2 and set(histogram)<={'3','4','5'}
    reports['shoulder_topology']=pole_distribution(meshes['transitioned'],reports['transitioned']['semantic_roles']['shoulder_transition.shoulders'])
    histogram=reports['shoulder_topology']['interior_valence_histogram']
    assert histogram.get('3')==6 and histogram.get('5')==6 and set(histogram)<={'3','4','5'}
    tangent=resolved_params(program,'junction_shoulder_patch')
    reports['junction_boundary_angles']=measured_boundary_angles(meshes['transitioned'],
        reports['transitioned']['semantic_roles']['junction_shoulder_patch.patch'],tangent['max_boundary_angle_radians'],
        meshes['finished'] if tangent.get('allow_sheet_boundary',False) else None)
    shoulder=resolved_params(program,'shoulder_transition')
    reports['shoulder_spacing']=shoulder_spacing_witnesses(meshes['transitioned'],reports['transitioned']['semantic_roles'],shoulder)
    reports['exterior']=combined_source_preservation(source,meshes['transitioned'],finished)
    targets=frozen_targets(legacy,finished,legacy_cage,source)
    save(folder/'frozen-regions.json',[r for r,_ in targets])
    changed,changed_program,reports['recovery'],derived_meshes,derived_exports,changed_export=recovery(binary,folder/'recovery',reference,program,cage_stage,meshes['transitioned'],meshes['smooth'])
    reports['changed_exact_physical_profile_preservation']=exact_retained_fields(meshes['finished'],changed,physical,preserve_ids=False)
    meshes['changed_cage']=changed
    exports['changed_cage']=changed_export
    assert derived_exports['baseline']==exports['smooth'],'reopened baseline GLB differs from fresh full recipe'
    meshes.update({'native_derived_'+key:value for key,value in derived_meshes.items()})
    exports.update({'native_derived_'+key:value for key,value in derived_exports.items()})
    for label,cli,recipe,cage,stage in [('finished',baseline_binary,finished,meshes['finished'],'cage'),
            ('transitioned',binary,program,meshes['transitioned'],cage_stage),
            ('changed',binary,changed_program,changed,cage_stage)]:
        # Append the original finite subdivision edit to the open authoring cage.
        if label=='changed':
            recipe=copy.deepcopy(program)
            recipe['parameters']=copy.deepcopy(changed_program['parameters'])
            for index,s in enumerate(changed_program['steps']):recipe['steps'][index]=s
        key='quality_'+label
        meshes[key],exports[key],reports[key]=evaluate(cli,folder/key,reference,
            subdivided(recipe,stage,len(cage['faces'])),'subdivision')
        reports[key]['quality']=measure_frozen(meshes[key],targets)
        if label=='finished':
            retained=json.loads((ROOT/'artifacts/authored-path-finishing/workflow/reference/quality_after/report.json').read_text())
            assert reports[key]['quality']['regions']==retained['regions']+retained['independent_authored_targets'],'fixed baseline quality changed'
        save(folder/key/'quality.json',reports[key]['quality'])
    reports['quality_comparisons']={label:compare_frozen(reports['quality_finished']['quality'],
        reports['quality_'+label]['quality']) for label in ('transitioned','changed')}
    save(folder/'report.json',dict(status='structural_acceptance_passed',quality_status='measured; inspect every regression',stages=reports))
    return meshes,exports,reports


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',required=True,type=Path)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--baseline-binary',type=Path,help='optional frozen historical executable; default uses current CLI with unchanged finished recipe')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--probe',action='store_true')
    args=parser.parse_args()
    if not args.out.resolve().is_relative_to(ROOT/'artifacts/local'):parser.error('output must be fresh under artifacts/local')
    args.baseline_binary=args.baseline_binary or args.binary
    if args.baseline_binary.resolve()==BASELINE.resolve():
        assert hashlib.sha256(args.baseline_binary.read_bytes()).hexdigest()==BASELINE_SHA,'frozen baseline executable changed'
    folder=fresh_output(args.out)
    paths=[ROOT/'docs/examples'/name for name in ['surface-topology-transitions.jsonl','authored-path-finishing.jsonl','authored-surface-paths.jsonl']]
    program,finished,legacy=map(load_program,paths)
    # Immutable source reference supplies represented curvature to free rows.
    # The compact template requires this immutable-source enrichment.
    import gzip
    with gzip.open(ROOT/'artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz','rt') as handle:
        source_reference=json.load(handle)
    references=bounded_source_references(source_reference)
    for step in program['steps']:
        operation=step.get('action',{}).get('operation',{})
        if operation.get('kind') in ('controlled_shoulder_transition','generated_pole_patch'):operation['params']['reference']=copy.deepcopy(references[operation['kind']])
        elif operation.get('kind')=='tangent_junction_patch':operation['params']['base']['reference']=copy.deepcopy(references[operation['kind']])
    save(folder/'enriched-full-recipe.json',program)
    inputs=[args.binary.resolve(),args.baseline_binary.resolve(),*paths,*sorted((ROOT/'scripts').glob('*.py'))]
    inputs += [ROOT/'artifacts/authored-path-finishing/workflow/reference'/name for name in
        ('base/model.mesh.json.gz','cage/model.mesh.json.gz','quality_after/report.json')]
    hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    for path in paths:(folder/path.name).write_bytes(path.read_bytes())
    sources=folder/'driver-sources'
    sources.mkdir()
    for path in inputs:
        if path.suffix=='.py':(sources/path.name).write_bytes(path.read_bytes())
    modes=['reference','gpu'] if args.mode=='both' else [args.mode]
    if args.mode=='both':
        # Each mode owns its recipes, clients, selectors and output directory.
        # Only verification scheduling overlaps; executors remain explicit.
        with ThreadPoolExecutor(max_workers=2) as pool:
            futures={mode:pool.submit(run,args.binary.resolve(),args.baseline_binary.resolve(),
                folder/mode,mode=='reference',copy.deepcopy(program),copy.deepcopy(finished),
                copy.deepcopy(legacy),args.probe) for mode in modes}
            results={mode:futures[mode].result() for mode in modes}
    else:
        mode=modes[0]
        results={mode:run(args.binary.resolve(),args.baseline_binary.resolve(),folder/mode,
            mode=='reference',program,finished,legacy,args.probe)}
    if args.mode=='both':assert results['reference'][:2]==results['gpu'][:2],'complete meshes or GLB bytes differ'
    assert hashes=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs},'inputs changed during acceptance'
    save(folder/'summary.json',dict(status='probe_passed' if args.probe else 'structural_acceptance_passed',
        quality_status='not_evaluated' if args.probe else 'measured; inspect every regression',probe_only=args.probe,input_sha256=hashes,
        exact_complete_mesh_and_glb_agreement=args.mode=='both',reports={k:v[2] for k,v in results.items()}))
    print(folder/'summary.json')


if __name__=='__main__':main()
