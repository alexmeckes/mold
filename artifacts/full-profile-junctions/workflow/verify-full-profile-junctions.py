#!/usr/bin/env python3
"""Focused immutable-domain quality probe for full-profile junction candidates.

Consumes published complete finite-subdivision meshes; never writes baseline
fixtures. Construction/backend/native evidence is separate from this independent
physical quality gate.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_modeling_composition import load_program
from full_profile_junction_oracles import frozen_targets, measure_frozen, junction_improvement, incoming_section_witnesses, section_role_coverage


def read(path):
    path=Path(path)
    with (gzip.open(path,'rt') if path.suffix=='.gz' else path.open()) as stream:
        return json.load(stream)


def fair_native_probe(binary, folder, weight, core_program=None, rows_dir=None):
    """Fast existing-fairing feasibility; this is not full-feature acceptance."""
    from authored_path_finishing_oracles import incidence
    retained=ROOT/'artifacts/surface-topology-transitions/workflow'
    native=retained/'reference/recovery/authoring.native.json.gz'
    source=read(retained/'reference/transitioned/model.mesh.json.gz')
    with gzip.open(native,'rt') as stream:(folder/'source.native.json').write_text(stream.read())
    client=Client(binary,folder,True,response_timeout=600)
    try:
        save(folder/'fair-contract.json',client.call(dict(command='describe_operation',operation='subdivision_constrained_fair')))
        backend=client.call(dict(command='capabilities'))
        assert backend['backend']=='explicit-reference'
        client.call(dict(command='load',expected_revision=0,path=str(folder/'source.native.json')))
        revision=client.call(dict(command='inspect'))['revision']
        client.call(dict(command='apply',request_id='bake-fair-probe',expected_revision=revision,commands=[dict(command='bake_program')]))
        mesh=client.call(dict(command='get_mesh'))['mesh']
        assert mesh==source, 'loaded checkpoint differs from complete frozen cage'
        # Geometric seed is a frozen authored location, never a generated ID.
        center=[-3.47269868850708,0.,.5969103574752808]
        vertices=[v for v,p in mesh['vertices'].items() if all(abs(p[i]-center[i])<1e-5 for i in range(3))]
        assert len(vertices)==1
        vertex=vertices[0]
        core_faces=None
        if core_program:
            from verify_connected_bevels import refs
            full={k for k,f in mesh['faces'].items() if vertex in map(str,f['vertices'])}
            uses=incidence(mesh)
            for _ in range(5):
                local=incidence(dict(mesh,faces={k:mesh['faces'][k] for k in full}))
                full.update(k for edge,owners in local.items() if len(owners)==1 for k,_,_ in uses[edge])
            assert len(full)==170
            recipe=read(core_program)
            params=next(step['action']['operation']['params'] for step in recipe['steps'] if step['name']=='full_profile_junction')
            save(folder/'profile-contract.json',client.call(dict(command='describe_operation',operation='profile_junction_patch')))
            revision=client.call(dict(command='inspect'))['revision']
            client.call(dict(command='apply',request_id='guided-core',expected_revision=revision,commands=[dict(command='operation',operation=dict(kind='profile_junction_patch',parameters=dict(faces=sorted(map(int,full)),params=params)),output_prefix='core')]))
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(folder/'core.mesh.json',mesh)
            vertex=refs(client,'core.vertices.junction_center')[0];center=mesh['vertices'][vertex]
            core_faces=set(refs(client,'core.core'));assert len(core_faces)==30
        row_controls=[]
        incoming_vertices=[]
        witnesses=read(ROOT/'docs/examples/full-profile-junction-witnesses.json')['sections']
        frozen_sections=[]
        for section in witnesses:
            ids=[]
            for point in section['positions']:
                matches=[v for v,p in mesh['vertices'].items() if p==point]
                assert len(matches)==1
                ids.append(matches[0])
            incoming_vertices.extend(ids)
            frozen_sections.append(dict(section,vertices=ids))
        core_pins=refs(client,'core.vertices.interior') if core_program else []
        if rows_dir:
            import math
            from verify_connected_bevels import refs
            save(folder/'row-contract.json',client.call(dict(command='describe_operation',operation='boundary_row_control')))
            for index in range(3):
                row_file=rows_dir/f'after-core-fans-{index}.json' if core_program else rows_dir/f'fans-{index}.json'
                data=read(row_file)
                section=list(map(str,data['section']))[::-1];controls=list(map(str,data['controls']))[::-1]
                assert len(section)==len(controls)==15
                incoming_vertices.extend(section)
                directions=[];spacing=[]
                for a,b in zip(section,controls):
                    # Explicit dyadic authored Cartesian offsets keep exact physical f64 targets.
                    offset=([1/1024,0,0],[0,-1/1024,0],[0,1/1024,0])[index]
                    target_point=[mesh['vertices'][b][i]+offset[i] for i in range(3)]
                    import struct
                    assert all(struct.unpack('f',struct.pack('f',v))[0]==v for v in target_point)
                    direction=[target_point[i]-mesh['vertices'][a][i] for i in range(3)]
                    length=math.sqrt(sum(v*v for v in direction));directions.append([v/length for v in direction]);spacing.append(length)
                row_params=dict(boundary_anchor=mesh['vertices'][str(data['section'][0])],anchor_tolerance=.001,rows=[dict(start_station=data['start_station'],directions=directions,spacing=spacing)],max_displacement=.05,max_distance=.05,max_boundary_angle_radians=1.5,allow_sheet_boundary=False)
                revision=client.call(dict(command='inspect'))['revision']
                client.call(dict(command='apply',request_id=f'row-{index}',expected_revision=revision,commands=[dict(command='operation',operation=dict(kind='boundary_row_control',parameters=dict(faces=list(map(int,data['faces'])),pins=[],params=row_params)),output_prefix=f'row{index}')]))
                row_controls.extend(refs(client,f'row{index}.vertices.controls'))
                mesh=client.call(dict(command='get_mesh'))['mesh']
            save(folder/'row-controlled.mesh.json',mesh)
        star={key for key,face in mesh['faces'].items() if vertex in map(str,face['vertices'])}
        assert len(star)==(5 if core_program else 10)
        uses=incidence(mesh);selected=set(core_faces or star)
        for _ in range(1 if core_faces else 2):
            local=incidence(dict(mesh,faces={k:mesh['faces'][k] for k in selected}))
            selected.update(k for edge,owners in local.items() if len(owners)==1 for k,_,_ in uses[edge])
        assert len(selected)==56
        selected_vertices={str(v) for key in selected for v in mesh['faces'][key]['vertices']}
        fair_pins=sorted((set(row_controls)|set(core_pins)|set(incoming_vertices))&selected_vertices,key=int)
        if core_pins:
            local=incidence(dict(mesh,faces={k:mesh['faces'][k] for k in selected}))
            boundary={v for edge,owners in local.items() if len(owners)==1 for v in edge}
            free=selected_vertices-boundary-set(fair_pins)
            assert free
            vertex=min(free,key=lambda v:sum((mesh['vertices'][v][i]-center[i])**2 for i in range(3)))
            center=mesh['vertices'][vertex]
            star={k for k,f in mesh['faces'].items() if vertex in map(str,f['vertices'])}
        # Independently evaluate the current finite vertex sample.
        faces=[mesh['faces'][k] for k in star];n=len(faces)
        face_mean=[sum(sum(mesh['vertices'][str(v)][i] for v in f['vertices'])/4 for f in faces)/n for i in range(3)]
        neighbors=[b if a==vertex else a for a,b in uses if vertex in (a,b)]
        midpoint_mean=[sum((center[i]+mesh['vertices'][v][i])/2 for v in neighbors)/n for i in range(3)]
        target=[(face_mean[i]+2*midpoint_mean[i]+(n-3)*center[i])/n for i in range(3)]
        key=min(star,key=lambda k:tuple(sum(mesh['vertices'][str(v)][i] for v in mesh['faces'][k]['vertices'])/4 for i in range(3)))
        face=mesh['faces'][key]
        params=dict(constraints=dict(positions=[dict(sample=dict(face=int(key),corner=list(map(str,face['vertices'])).index(vertex),triangle=0,barycentric=[1,0,0]),target=target)],frames=[],views=[],max_angle_radians=.1,solver=dict(regularization=.001,iterations=256,tolerance=.001,max_displacement=.25,max_error=.02)),bending_weight=weight,min_bending_reduction=0.)
        revision=client.call(dict(command='inspect'))['revision']
        # IDs here were read from this exact native revision; they are not saved recipe dependencies.
        client.call(dict(command='apply',request_id='fair-probe',expected_revision=revision,commands=[dict(command='operation',operation=dict(kind='subdivision_constrained_fair',parameters=dict(faces=sorted(map(int,selected)),pins=list(map(int,fair_pins)),params=params)),output_prefix='fair')]))
        cage=client.call(dict(command='get_mesh'))['mesh'];save(folder/'cage.mesh.json',cage)
        assert all(cage['vertices'][v]==mesh['vertices'][v] for v in row_controls+incoming_vertices+core_pins), 'fairing moved an authored row control, incoming section or core guide'
        save(folder/'incoming-sections.json',incoming_section_witnesses(source,cage,frozen_sections))
        revision=client.call(dict(command='inspect'))['revision']
        client.call(dict(command='apply',request_id='fair-probe-subdivision',expected_revision=revision,commands=[dict(command='operation',operation=dict(kind='subdivide',parameters=dict(faces=sorted(map(int,cage['faces'])))),output_prefix='quality')]))
        path=folder/'quality.mesh.json';save(path,client.call(dict(command='get_mesh'))['mesh'])
        save(folder/'construction.json',dict(scope='existing constrained-fair feasibility only',executor='explicit-reference',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),native_sha256=hashlib.sha256(native.read_bytes()).hexdigest(),source_exact=True,params=params))
        return path
    finally:client.close()


def workflow_program():
    """Restore exact old source submeshes to the compact public recipe."""
    from surface_topology_transition_oracles import bounded_source_references
    program=load_program(ROOT/'docs/examples/full-profile-junctions.jsonl')
    source=read(ROOT/'artifacts/surface-topology-transitions/workflow/reference/source/model.mesh.json.gz')
    references=bounded_source_references(source)
    for step in program['steps']:
        operation=step['action'].get('operation',{})
        if operation.get('kind') in ('generated_pole_patch','controlled_shoulder_transition'):
            operation['params']['reference']=references[operation['kind']]
        elif operation.get('kind')=='tangent_junction_patch':
            operation['params']['base']['reference']=references[operation['kind']]
    return program


def fair_stage_audit(binary, folder, program):
    """CPU-derived prospective audit of the exact intermediate fairing step."""
    import copy
    retained=ROOT/'artifacts/surface-topology-transitions/workflow'
    native=folder/'fair-source.native.json'
    with gzip.open(retained/'reference/recovery/authoring.native.json.gz','rt') as stream:native.write_text(stream.read())
    client=Client(binary,folder,True,response_timeout=600)
    try:
        client.call(dict(command='load',expected_revision=0,path=str(native)))
        revision=client.call(dict(command='inspect'))['revision']
        step=next(s for s in program['steps'] if s['name']=='junction_fair')
        params=copy.deepcopy(step['action']['operation']['params'])
        face=params['constraints']['positions'][0]['sample']['face']
        client.call(dict(command='apply',request_id='fair-audit-select',expected_revision=revision,commands=[dict(command='bake_program'),dict(command='select_target',name='fair_patch',target=step['action']['target']),dict(command='select_target',name='fair_sample',target=face),dict(command='select_target',name='fair_pins',target=step['action']['operation']['pins'])]))
        params['constraints']['positions'][0]['sample']['face']='fair_sample'
        revision=client.call(dict(command='inspect'))['revision']
        report=client.call(dict(command='character_surface',expected_revision=revision,request=dict(kind='inspect_subdivision_constrained_fair',selection='fair_patch',pins='fair_pins',params=params)))
        save(folder/'fairing-audit.json',dict(scope='prospective intermediate fairing before topology replacement and rows; not a final changed-topology bending claim',executor='cpu-derived-surface',result=report))
        return report
    finally:client.close()


def run_workflow_backend(binary, folder, reference, program, staged=False, full_proof=None):
    import copy
    from verify_authored_path_finishing import build, capabilities, export_mesh, inspect_stage
    from verify_quad_profile_graph import prefix
    from verify_connected_bevels import canonical_mesh, refs
    from full_profile_junction_oracles import exact_outside_patch, final_surface_lock
    retained=ROOT/'artifacts/surface-topology-transitions/workflow'
    source=read(retained/'reference/transitioned/model.mesh.json.gz')
    folder.mkdir()
    client=Client(binary,folder,reference,response_timeout=900)
    meshes={};exports={};reports={}
    cage_program=prefix(program,'profile_row_2')
    if staged:
        start=next(i for i,s in enumerate(cage_program['steps']) if s['name']=='junction_fair')
        cage_program['steps']=cage_program['steps'][start:]
        cage_program['parameters']={k:v for k,v in cage_program['parameters'].items() if k=='junction_guide_z'}
    save(folder/'active-program.json',cage_program)
    def revision():return client.call(dict(command='inspect'))['revision']
    def apply(name, commands):
        return client.call(dict(command='apply',request_id=name,expected_revision=revision(),commands=commands))
    def export(name, closed=False):
        mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[name]=mesh
        reports[name]=inspect_stage(client,mesh,closed);exports[name]=export_mesh(client,folder,name,mesh)
        client.call(dict(command='view',path=str(folder/(name+'-viewer.html'))))
        return mesh
    def load(path):client.call(dict(command='load',path=str(path),expected_revision=revision()))
    try:
        reports['executor']=capabilities(client,reference)
        for name in ('profile_junction_patch','boundary_row_control','subdivision_constrained_fair'):
            save(folder/(name+'-contract.json'),client.call(dict(command='describe_operation',operation=name)))
        if staged:
            native=folder/'upstream-source.native.json'
            with gzip.open(retained/'compact-reference-checkpoint/baseline.native.json.gz','rt') as stream:native.write_text(stream.read())
            client.call(dict(command='load',expected_revision=0,path=str(native)))
            assert client.call(dict(command='get_mesh'))['mesh']==source
            apply('bake-upstream-source',[dict(command='bake_program')])
            apply('define-finishing-program',[dict(command='define_program',program=cage_program)])
            reports['persistence_scope']=dict(active='five finishing steps over exact immutable transitioned source cage',upstream_controls='retained in separate complete original recipe and full-construction baseline native; changing upstream source requires rebuilding the finishing base',source_exact=True)
        else:
            build(client,cage_program,'profile_row_2')
        cage=export('cage')
        reports['roles']={name:refs(client,name) for name in (
            'full_profile_junction.core','full_profile_junction.patch',
            'full_profile_junction.vertices.poles_3','full_profile_junction.vertices.poles_5',
            *[f'profile_row_{i}.vertices.controls' for i in range(3)])}
        assert len(cage['faces'])==1023
        from surface_topology_transition_oracles import pole_distribution
        reports['pole_topology']=pole_distribution(cage,reports['roles']['full_profile_junction.core'])
        assert reports['pole_topology']['maximum_interior_valence']<=5
        baseline=folder/'baseline.native.json';client.call(dict(command='save',path=str(baseline)))
        print(folder.name+(': staged finishing cage/native saved' if staged else ': full program cage/native saved'),flush=True)
        guide=cage_program['parameters']['junction_guide_z']['value']+1/1048576
        request=dict(command='prepare',request_id='guide-coordinate-edit',expected_revision=revision(),commands=[dict(command='set_parameters',values=dict(junction_guide_z=guide))])
        prepared=client.call(request)
        assert client.call(dict(command='get_mesh'))['mesh']==cage
        client.call(dict(command='commit',token=prepared['token']))
        replay=client.call(dict(request,command='apply'));assert replay['receipt']['replayed']
        changed=export('changed_cage')
        assert canonical_mesh(cage)!=canonical_mesh(changed)
        edited=folder/'edited.native.json';client.call(dict(command='save',path=str(edited)))
        assert max(baseline.stat().st_size,edited.stat().st_size)<=64*1024*1024
        # Reject a changed guide outside its declared parameter interval atomically.
        before=client.call(dict(command='get_mesh'))['mesh']
        rejected_revision=revision()
        failed=client.call(dict(command='apply',request_id='reject-guide-range',expected_revision=revision(),commands=[dict(command='set_parameters',values=dict(junction_guide_z=guide+1.))]),ok=False)
        assert client.call(dict(command='get_mesh'))['mesh']==before
        assert revision()==rejected_revision
        rejected_native=folder/'after-rejection.native.json'
        client.call(dict(command='save',path=str(rejected_native)))
        from verify_surface_profiles import native_payload
        prior,prior_allocator=native_payload(edited);after,after_allocator=native_payload(rejected_native)
        assert prior==after and after_allocator>=prior_allocator, 'rejection changed revision, program, selections, history or request ledger'
        client.call(dict(command='undo',expected_revision=revision()));assert client.call(dict(command='get_mesh'))['mesh']==cage
        client.call(dict(command='redo',expected_revision=revision()));assert client.call(dict(command='get_mesh'))['mesh']==changed
        # Privately regenerate the baseline guide, then discard without publication.
        selection=dict(command='set_parameters',values=dict(junction_guide_z=cage_program['parameters']['junction_guide_z']['value']))
        private=client.call(dict(command='prepare',request_id='private-discard',expected_revision=revision(),commands=[selection]))
        client.call(dict(command='discard',token=private['token']));assert client.call(dict(command='get_mesh'))['mesh']==changed
        reports['recovery']=dict(preview_commit=True,preview_discard=True,replay=True,undo_redo=True,rejection=failed['diagnostic'],
            native_bytes={p.name:p.stat().st_size for p in (baseline,edited)},rejection_stage='early parameter interval validation',rejected_payload_preserved_except_allocator=True,guide_coordinate=dict(before=cage_program['parameters']['junction_guide_z']['value'],after=guide))
        frozen=read(ROOT/'docs/examples/full-profile-junction-witnesses.json')['sections']
        sections=[]
        for section in frozen:
            ids=[]
            for point in section['positions']:
                matches=[v for v,p in source['vertices'].items() if p==point];assert len(matches)==1;ids.append(matches[0])
            sections.append(dict(section,vertices=ids))
        # Exact source geometric query scope: union of full replacement and row subdisks.
        def targets(mesh,target):
            src=target['source']
            if src['kind']=='union':return set().union(*(targets(mesh,t) for t in src['targets']))
            if src['kind']=='adjacent_faces':
                from authored_path_finishing_oracles import incidence
                result=targets(mesh,src['target']);uses=incidence(mesh)
                for _ in range(src['hops']):
                    local=incidence(dict(mesh,faces={k:mesh['faces'][k] for k in result}))
                    result.update(k for e,o in local.items() if len(o)==1 for k,_,_ in uses[e])
                return result
            q=src['query'];result=set()
            for key,face in mesh['faces'].items():
                points=[mesh['vertices'][str(v)] for v in face['vertices']]
                if q['mode']=='contained':hit=all(all(q['min'][i]<=p[i]<=q['max'][i] for i in range(3)) for p in points)
                else:hit=all(min(p[i] for p in points)<=q['max'][i] and max(p[i] for p in points)>=q['min'][i] for i in range(3))
                if hit:result.add(key)
            assert target['min_count']<=len(result)<=target['max_count']
            return result
        # Reconstruct the original selection scope before its interior IDs retire.
        initial_center=[-3.47269868850708,0.,.5969103574752808]
        scope_seed=dict(source=dict(kind='query',query=dict(kind='face_bounds',min=[v-1e-5 for v in initial_center],max=[v+1e-5 for v in initial_center],mode='intersects')),entity_kind='face',min_count=10,max_count=10)
        scope=targets(source,dict(source=dict(kind='adjacent_faces',target=scope_seed,hops=5),entity_kind='face',min_count=170,max_count=170))
        # Row targets include replaced IDs; select original faces with identical geometry boxes where present.
        for index in range(3):
            row=next(s for s in program['steps'] if s['name']==f'profile_row_{index}')
            def boxes(t):
                src=t['source']
                return sum((boxes(v) for v in src['targets']),[]) if src['kind']=='union' else [src['query']]
            for q in boxes(row['action']['target']):
                scope.update(key for key,f in source['faces'].items() if all(all(q['min'][i]<=source['vertices'][str(v)][i]<=q['max'][i] for i in range(3)) for v in f['vertices']))
        assert len(scope)==230, ('original physical blend scope changed',len(scope))
        native_source=read(retained/'compact-reference-checkpoint/baseline.native.json.gz')['payload']['content']
        bands={name:[str(e['id']) for e in native_source['outputs']['border.'+name]['entities'] if e['kind']=='face'] for name in ('floor','floor_collar','walls','shoulder_collar','shoulder_transition')}
        reports['full_profile_selection']=section_role_coverage(source,scope,bands)
        reports['core_operation_source_scope']=dict(faces=170,topology_core_faces=30,outer_shoulder_transition='covered by the complete 230-face combined blend and three row subdisks')
        # Original row fan scope is also explicitly retained as physical positions in source witnesses.
        for label,path,expected in [('baseline',baseline,cage),('changed',edited,changed)]:
            load(path);assert client.call(dict(command='get_mesh'))['mesh']==expected
            assert client.call(dict(command='inspect'))['program']['parameters']['junction_guide_z']['value']==(guide if label=='changed' else cage_program['parameters']['junction_guide_z']['value'])
            reports[label+'_incoming_sections']=incoming_section_witnesses(source,expected,sections)
            # All changed original entities must belong to the geometric blend scope.
            removed={k for k,f in source['faces'].items() if k not in expected['faces'] or f!=expected['faces'][k] or any(source['vertices'][str(v)]!=expected['vertices'].get(str(v)) for v in f['vertices'])}
            assert removed<=scope,('changed exterior face',removed-scope)
            reports[label+'_outside']=exact_outside_patch(source,expected,scope)
            apply('bake-'+label,[dict(command='bake_program')])
            apply('quality-'+label,[dict(command='operation',operation=dict(kind='subdivide',parameters=dict(faces=list(map(int,expected['faces'])))))])
            quality=export('quality_'+label)
            lock=next(s for s in program['steps'] if s['name']=='junction_fair')['action']['operation']['params']['constraints']
            reports[label+'_final_lock']=final_surface_lock(quality,lock['positions'][0]['target'],lock['solver']['max_error'])
            load(path);apply('bake-shell-'+label,[dict(command='bake_program')])
            apply('shell-'+label,[dict(command='operation',operation=dict(kind='directional_quad_shell',parameters=dict(faces=list(map(int,expected['faces'])),params=dict(thickness=.0625,placement='centered',direction=[0,0,1]))))])
            shell=export('shell_'+label,True)
            apply('smooth-'+label,[dict(command='operation',operation=dict(kind='subdivide',parameters=dict(faces=list(map(int,shell['faces'])))))])
            smooth=client.call(dict(command='get_mesh'))['mesh']
            apply('shade-'+label,[dict(command='operation',operation=dict(kind='set_face_shading',parameters=dict(faces=list(map(int,smooth['faces'])),shading='smooth')))])
            export('smooth_'+label,True)
        audit_folder=folder/'fairing-audit';audit_folder.mkdir()
        reports['intermediate_fairing']=fair_stage_audit(binary,audit_folder,program)
        if full_proof:
            assert full_proof.is_dir(), 'full construction proof directory is missing'
            def proof_mesh(name):
                path=full_proof/name
                return read(path if path.exists() else path.with_name(path.name+'.gz'))
            assert canonical_mesh(cage)==canonical_mesh(proof_mesh('cage.mesh.json'))
            assert canonical_mesh(changed)==canonical_mesh(proof_mesh('changed.mesh.json'))
            assert len({tuple(v) for v in cage['vertices'].values()})==len(cage['vertices'])==1068
            assert len({tuple(v) for v in changed['vertices'].values()})==len(changed['vertices'])==1068
            reports['full_construction_fidelity']=dict(baseline_canonical_mesh_equal=True,edited_canonical_mesh_equal=True,unique_positions_per_cage=1068,comparison='indexed topology and fields up to ID remapping, with no coincident-position ambiguity',proof_directory=str(full_proof))
        save(folder/'report.json',reports)
        return meshes,exports,reports
    finally:client.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    inputs=parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument('--candidate',type=Path)
    inputs.add_argument('--fair-native-probe',action='store_true')
    inputs.add_argument('--workflow',action='store_true')
    parser.add_argument('--full-construction-proof',type=Path,default=ROOT/'artifacts/full-profile-junctions/checks/full-history-native-limit',help='Retained complete-construction baseline and edited cage proof directory')
    parser.add_argument('--staged',action='store_true',help='Keep editable finishing steps over an exact frozen upstream source cage')
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='reference')
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--fair-weight',type=float,default=.2)
    parser.add_argument('--rows-dir',type=Path,help='Three explicit frozen row probe inputs fans-0..2.json')
    parser.add_argument('--core-program',type=Path,help='Optional enriched guided program for combined core plus existing-fair feasibility')
    parser.add_argument('--baseline',type=Path,default=ROOT/'artifacts/surface-topology-transitions/workflow/reference/quality_transitioned/model.mesh.json.gz')
    parser.add_argument('--out',required=True,type=Path)
    args=parser.parse_args()
    folder=fresh_output(args.out)
    if args.workflow:
        from concurrent.futures import ThreadPoolExecutor
        from verify_connected_bevels import canonical_mesh
        program=workflow_program();save(folder/'enriched-program.json',program)
        legacy=load_program(ROOT/'artifacts/surface-topology-transitions/workflow/authored-surface-paths.jsonl')
        finished=load_program(ROOT/'artifacts/surface-topology-transitions/workflow/authored-path-finishing.jsonl')
        retained=ROOT/'artifacts/surface-topology-transitions/workflow'
        targets=frozen_targets(legacy,finished,read(retained/'reference/legacy-cage/model.mesh.json.gz'),read(retained/'reference/source/model.mesh.json.gz'))
        baseline_quality=read(retained/'reference/quality_transitioned/quality.json')
        choices=[('reference',True)] if args.mode=='reference' else [('gpu',False)] if args.mode=='gpu' else [('reference',True),('gpu',False)]
        results={}
        with ThreadPoolExecutor(max_workers=len(choices)) as pool:
            pending={name:pool.submit(run_workflow_backend,args.binary.resolve(),folder/name,reference,program,args.staged,args.full_construction_proof.resolve()) for name,reference in choices}
            for name,future in pending.items():
                meshes,exports,reports=future.result()
                for label in ('baseline','changed'):
                    measured=measure_frozen(meshes['quality_'+label],targets)
                    save(folder/name/('quality-'+label+'.json'),measured)
                    reports['quality_'+label]=junction_improvement(baseline_quality,measured)
                save(folder/name/'report.json',reports)
                results[name]=(meshes,exports,reports)
        parity={}
        if len(results)==2:
            left,right=results['reference'],results['gpu']
            assert left[0].keys()==right[0].keys()
            for name in left[0]:
                assert left[0][name]==right[0][name],name
                assert canonical_mesh(left[0][name])==canonical_mesh(right[0][name]),name
                assert left[1][name]==right[1][name],name
                parity[name]=dict(indexed_complete_mesh_equal=True,canonical_mesh_equal=True,glb_bytes_equal=True)
        save(folder/'summary.json',dict(status='passed',quality_gate_percent=1.,program_sha256=hashlib.sha256(json.dumps(program,sort_keys=True).encode()).hexdigest(),binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),executors={name:value[2]['executor'] for name,value in results.items()},backend_parity=parity))
        return
    if args.fair_native_probe:
        construction=folder/'construction';construction.mkdir()
        args.candidate=fair_native_probe(args.binary.resolve(),construction,args.fair_weight,args.core_program,args.rows_dir)
    retained=ROOT/'artifacts/surface-topology-transitions/workflow'
    source=read(retained/'reference/source/model.mesh.json.gz')
    legacy=read(retained/'reference/legacy-cage/model.mesh.json.gz')
    finished=load_program(retained/'authored-path-finishing.jsonl')
    original=load_program(retained/'authored-surface-paths.jsonl')
    targets=frozen_targets(original,finished,legacy,source)
    before=measure_frozen(read(args.baseline),targets)
    after=measure_frozen(read(args.candidate),targets)
    save(folder/'baseline-quality.json',before)
    save(folder/'candidate-quality.json',after)
    junction_deltas=[dict(target_family=before['target_families'][i],
        before=a['metrics']['normal_error_rms_degrees'],after=b['metrics']['normal_error_rms_degrees'],
        reduction_degrees=a['metrics']['normal_error_rms_degrees']-b['metrics']['normal_error_rms_degrees'],
        reduction_percent=100*(a['metrics']['normal_error_rms_degrees']-b['metrics']['normal_error_rms_degrees'])/a['metrics']['normal_error_rms_degrees'])
        for i,(a,b) in enumerate(zip(before['regions'],after['regions'])) if a['region']['name']=='shared_branch_junction']
    report=dict(predeclared_minimum_junction_normal_rms_reduction_percent=1.,junction_deltas=junction_deltas,input_sha256={str(p):hashlib.sha256(p.read_bytes()).hexdigest()
        for p in (args.baseline,args.candidate)},coverage=after['coverage'])
    try:
        report.update(junction_improvement(before,after))
    except AssertionError as error:
        from full_profile_junction_oracles import compare_frozen
        report.update(status='failed',error=str(error),all_domain_comparisons=compare_frozen(before,after))
        save(folder/'report.json',report)
        raise
    save(folder/'report.json',report)


if __name__=='__main__':main()
