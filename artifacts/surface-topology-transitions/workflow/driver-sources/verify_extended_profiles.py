#!/usr/bin/env python3
"""Editable chest armor: circuit border, oblique variable Y rib, outlet, shell.

All outputs are fresh; reference and actual GPU execution are explicitly selected.
Independent finite geometry checks are separate from exact executor comparisons.
"""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import sys
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_modeling_composition import load_program
from verify_quad_profile_graph import prefix
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_connected_bevels import refs, canonical_mesh
from verify_curved_modeling import connectivity

STAGES = ['colors', 'border', 'reinforcement', 'outlet', 'shell', 'smooth']


def signed_volume(mesh):
    total = 0.
    for face in mesh['faces'].values():
        p = [mesh['vertices'][str(v)] for v in face['vertices']]
        triangles = [(0,1,3),(1,2,3)] if face.get('quad_diagonal') == 'one_three' else [(0,1,2),(0,2,3)]
        for i,j,k in triangles:
            a,b,c=p[i],p[j],p[k]
            cross=[b[1]*c[2]-b[2]*c[1], b[2]*c[0]-b[0]*c[2], b[0]*c[1]-b[1]*c[0]]
            total += sum(x*y for x,y in zip(a,cross))/6
    return total


def finite_feature_checks(client, stage, mesh):
    report = {}
    if stage == 'reinforcement':
        centers = refs(client, 'reinforcement.vertices.junctions') if client else [v for v,p in mesh['vertices'].items() if p==[.125,.125,.125]]
        assert len(centers)==1
        assert mesh['vertices'][centers[0]] == [.125,.125,.125]
        # Three authored non-collinear arm directions form an oblique Y.
        directions=[[-2.125,-.125],[1.875,-.125],[-.125,1.875]]
        cross=lambda a,b:a[0]*b[1]-a[1]*b[0]
        assert all(abs(cross(a,b))>.01 for i,a in enumerate(directions) for b in directions[i+1:])
        report['independent_oblique_junction_position'] = mesh['vertices'][centers[0]]
        points=list(mesh['vertices'].values())
        # Original graph node at the widened attachment has a local station depth.
        assert any(abs(p[0]-2)<1e-7 and abs(p[1])<1e-7 and abs(p[2]-.09375)<1e-7 for p in points)
        report['independent_station_node_depth']=.09375
        # Independent station cross-section witnesses: right run direction is
        # (15,-1)/sqrt(226), and the authored station interpolates wall knot ratios.
        normal=[1/math.sqrt(226),15/math.sqrt(226)]
        witnesses=[]
        for radius,depth in [(.34375,.09375),(.46875,.0703125),(.59375,0.),(.71875,0.)]:
            for sign in (-1,1):
                expected=[2+sign*radius*normal[0],sign*radius*normal[1],depth]
                error=min(max(abs(a-b) for a,b in zip(expected,p)) for p in points)
                assert error<2e-6,(expected,error)
                witnesses.append(dict(half_width=radius,depth=depth,maximum_coordinate_error=error))
        report['independent_variable_station_section']=witnesses
    if stage == 'border':
        # Every retained island face and vertex is checked by the caller, rather
        # than assuming matching CPU/GPU output proves locality.
        report['recess_depth_bounds']=[min(p[2] for p in mesh['vertices'].values()),max(p[2] for p in mesh['vertices'].values())]
        assert abs(report['recess_depth_bounds'][0]+.0625)<1e-7
        assert report['recess_depth_bounds'][1]==0.
    if stage == 'outlet':
        boundary={}
        for f in mesh['faces'].values():
            vs=list(map(str,f['vertices']))
            for a,b in zip(vs,vs[1:]+vs[:1]):
                edge=tuple(sorted((a,b)));boundary[edge]=boundary.get(edge,0)+1
        mouth={v for e,n in boundary.items() if n==1 for v in e if abs(mesh['vertices'][v][0]-4)<1e-7}
        depths={round(mesh['vertices'][v][2],7) for v in mouth}
        assert -.125 in depths and 0. in depths
        report['true_sheet_boundary_outlet_depths']=sorted(depths)
    return report


def assert_position_change(before, after):
    before_positions=sorted(tuple(p) for p in before['vertices'].values())
    after_positions=sorted(tuple(p) for p in after['vertices'].values())
    assert before_positions!=after_positions, 'regeneration did not change ID-independent positions'


def recovery(client, folder, baseline, stage):
    def junction(mesh, depth):
        if stage in ('reinforcement','outlet'):
            ids=refs(client,'reinforcement.vertices.junctions')
            assert len(ids)==1
            assert mesh['vertices'][ids[0]]==[.125,.125,depth]
    path=folder/'editable.native.json';client.call(dict(command='save',path=str(path)))
    # Vary the pole alone: allocation changes cannot establish a shape change.
    pole_request=dict(command='apply',request_id='pole-only',expected_revision=1,
                      commands=[dict(command='set_parameters',values={'end_pole':.5})])
    prepared=client.call(dict(pole_request,command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='discard',token=prepared['token']))
    client.call(pole_request)
    pole_only=client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(pole_only)==connectivity(baseline)
    assert_position_change(baseline,pole_only)
    assert canonical_mesh(pole_only)!=canonical_mesh(baseline)
    junction(pole_only,.125)
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh']==baseline
    request=dict(command='apply',request_id='regenerate-rib',expected_revision=3,
                 commands=[dict(command='set_parameters',values={'rib_depth':.109375,'end_pole':.5})])
    client.call(request)
    assert client.call(request)['receipt']['replayed']
    changed=client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed)==connectivity(baseline)
    assert_position_change(baseline,changed)
    assert_position_change(pole_only,changed)
    junction(changed,.109375)
    before=folder/'before-rejection.native.json';after=folder/'after-rejection.native.json'
    client.call(dict(command='save',path=str(before)))
    failed=client.call(dict(command='apply',request_id='reject-out-of-range',expected_revision=4,
        commands=[dict(command='set_parameters',values={'rib_depth':1.})]),ok=False)
    assert failed['revision']==4 and client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='save',path=str(after)))
    old,new=(json.loads(p.read_text())['payload'] for p in (before,after))
    assert new.pop('next_id')>=old.pop('next_id')
    assert old==new, 'rejection changed published native content/history/requests'
    client.call(dict(command='undo',expected_revision=4));assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='redo',expected_revision=5));assert client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='load',expected_revision=6,path=str(path)))
    client.call(dict(request,request_id='native-regenerate',expected_revision=1))
    native=client.call(dict(command='get_mesh'))['mesh']
    assert canonical_mesh(native)==canonical_mesh(changed)
    junction(native,.109375)
    return dict(private_preview_discard=True,replay=True,regeneration=True,
                pole_only_id_independent_geometry_change=True,
                depth_and_pole_id_independent_geometry_change=True,
                independent_regenerated_junction_depth=.109375 if stage in ('reinforcement','outlet') else None,
                regenerated_parameters={'rib_depth':.109375,'end_pole':.5},
                published_native_payload_rollback_exact_except_allocator_watermark=True,
                rejection_atomic=True,undo_redo=True,native_continuation=True),changed,pole_only,native


def derive_from_cage(client, folder, program, previous=None):
    continued=folder/'continued.native.json'
    client.call(dict(command='save',path=str(continued)))
    meshes,exports,reports={},{},{}
    for variant,checkpoint,depth,pole in [('baseline',folder/'editable.native.json',.125,.375),
                                          ('changed',continued,.109375,.5)]:
        target=folder/('derived_'+variant);target.mkdir()
        revision=client.call(dict(command='inspect'))['revision']
        client.call(dict(command='load',expected_revision=revision,path=str(checkpoint)))
        restored=client.call(dict(command='inspect'))
        parameters=restored['program']['parameters']
        assert parameters['rib_depth']['value']==depth and parameters['end_pole']['value']==pole
        full=copy.deepcopy(program);full['parameters']=parameters
        save(target/'program.json',full)
        client.call(dict(command='apply',request_id='derive-'+variant,expected_revision=restored['revision'],
                         commands=[dict(command='replace_program',program=full)]))
        assert client.call(dict(command='inspect'))['program']['parameters']==parameters
        mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[variant]=mesh
        reports[variant]=inspect_mesh(mesh,True)
        assert len(mesh['faces'])==7720 and len(mesh['vertices'])==7722
        if variant=='baseline' and previous:
            assert canonical_mesh(mesh)==canonical_mesh(previous['mesh'])
        if variant=='changed':assert_position_change(meshes['baseline'],mesh)
        save(target/'mesh.json',mesh)
        client.call(dict(command='export_glb',path=str(target/'model.glb')))
        client.call(dict(command='view',path=str(target/'viewer.html')))
        exports[variant]=(target/'model.glb').read_bytes()
        if variant=='baseline' and previous:
            assert exports[variant]==previous['glb']
        reports[variant].update(restored_parameters=parameters,authoring_checkpoint_bytes=checkpoint.stat().st_size,
                                canonical_recorded_baseline_match=bool(previous) if variant=='baseline' else None)
    return meshes,exports,reports


def recorded_baselines(folder, program):
    meshes,exports,reports={},{},{}
    for stage in STAGES:
        path=folder/stage
        mesh=json.loads((path/'mesh.json').read_text());meshes[stage]=mesh
        exports[stage]=(path/'model.glb').read_bytes()
        reports[stage]=inspect_mesh(mesh,stage in ('shell','smooth'))
        reports[stage]['feature']=finite_feature_checks(None,stage,mesh)
    retained=0
    for key,face in meshes['colors']['faces'].items():
        if all(-7<=meshes['colors']['vertices'][str(v)][0]<=-5 and
               -7<=meshes['colors']['vertices'][str(v)][1]<=-5 for v in face['vertices']):
            assert meshes['border']['faces'][key]==face
            assert all(meshes['border']['vertices'][str(v)]==meshes['colors']['vertices'][str(v)] for v in face['vertices'])
            retained+=1
    assert retained==4
    reports['border']['exact_retained_island_faces']=retained
    source,shell=meshes['outlet'],meshes['shell']
    assert len(shell['vertices'])==2*len(source['vertices'])
    assert len(shell['faces'])==2*len(source['faces'])+reports['outlet']['boundary_edges']
    volume=signed_volume(shell);expected=144*program['parameters']['thickness']['value']
    assert abs(volume-expected)<1e-4
    reports['shell']['independent_volume']=dict(expected=expected,measured=volume)
    inspect_subdivision(shell,meshes['smooth'])
    # The previous run completed its Y audit before encountering the bounded
    # high-detail checkpoint rejection. Recheck those source artifacts directly.
    y=folder/'reinforcement'
    for suffix in ('pole_only','regenerated','native_continued'):
        mesh=json.loads((y/(suffix+'.mesh.json')).read_text())
        meshes['reinforcement_'+suffix]=mesh
        assert connectivity(mesh)==connectivity(meshes['reinforcement'])
    assert_position_change(meshes['reinforcement'],meshes['reinforcement_pole_only'])
    assert_position_change(meshes['reinforcement_pole_only'],meshes['reinforcement_regenerated'])
    assert canonical_mesh(meshes['reinforcement_regenerated'])==canonical_mesh(meshes['reinforcement_native_continued'])
    assert [.125,.125,.109375] in meshes['reinforcement_regenerated']['vertices'].values()
    old,new=(json.loads((y/name).read_text())['payload'] for name in ('before-rejection.native.json','after-rejection.native.json'))
    assert new.pop('next_id')>=old.pop('next_id') and new==old
    exports['reinforcement_regenerated']=(y/'regenerated.glb').read_bytes()
    protocol=json.loads((folder/'smooth/protocol.json').read_text())
    rejected=protocol[-1]
    assert rejected['request']['command']=='save' and rejected['response']['ok'] is False
    assert 'checkpoint exceeds 64 MiB bound' in rejected['response']['error']
    reports['recorded_checkpoint_rejection']='high-detail save exceeded existing 64 MiB bound; original failed run is unchanged'
    return meshes,exports,reports


def resume(binary, output, reference, program, recorded):
    output.mkdir()
    meshes,exports,reports=recorded_baselines(recorded/output.name,program)
    folder=output/'authoring_cage';folder.mkdir()
    client=Client(binary,folder,reference,response_timeout=600)
    try:
        caps=client.call(dict(command='capabilities'))
        assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        client.call(dict(command='describe_operation',operation='quad_profile_network_extended'))
        request=dict(command='apply',request_id='build',expected_revision=0,
                     commands=[dict(command='define_program',program=prefix(program,'outlet'))])
        preview=client.call(dict(request,command='prepare'))
        assert not client.call(dict(command='get_mesh'))['mesh']['faces']
        client.call(dict(command='commit',token=preview['token']))
        assert client.call(request)['receipt']['replayed']
        cage=client.call(dict(command='get_mesh'))['mesh']
        assert cage==meshes['outlet']
        save(folder/'mesh.json',cage)
        reports['authoring_cage_recovery'],changed,pole_only,native=recovery(client,folder,cage,'outlet')
        for suffix,value in [('regenerated',changed),('pole_only',pole_only),('native_continued',native)]:
            meshes['outlet_'+suffix]=value;save(folder/(suffix+'.mesh.json'),value)
        client.call(dict(command='export_glb',path=str(folder/'regenerated.glb')))
        exports['outlet_regenerated']=(folder/'regenerated.glb').read_bytes()
        derived,derived_exports,derived_reports=derive_from_cage(client,folder,program,
            dict(mesh=meshes['smooth'],glb=exports['smooth']))
        for variant,value in derived.items():meshes['derived_'+variant]=value
        for variant,value in derived_exports.items():exports['derived_'+variant]=value
        reports['derived_from_reopened_cage']=derived_reports
        recorded_rejection=reports.pop('recorded_checkpoint_rejection')
        report=dict(backend=caps['backend'],adapter=caps['adapter'],stages=reports,
                    recorded_rejection=recorded_rejection,
                    persistence='native authoring cage plus separately retained complete recipe; high-detail native size bound unchanged')
        save(output/'report.json',report)
        print(f'{output.name}: authoring cage and derived baseline/changed finish verified',flush=True)
        return meshes,exports,report
    finally:client.close()


def run(binary, output, reference, program):
    output.mkdir();meshes={};exports={};reports={}
    for stage in STAGES:
        folder=output/stage;folder.mkdir()
        client=Client(binary,folder,reference,response_timeout=600)
        try:
            caps=client.call(dict(command='capabilities'))
            assert (caps['backend']=='explicit-reference')==reference
            if not reference: assert caps['adapter']
            client.call(dict(command='describe_operation',operation='quad_profile_network_extended'))
            request=dict(command='apply',request_id='build',expected_revision=0,
                         commands=[dict(command='define_program',program=prefix(program,stage))])
            private=client.call(dict(request,command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit',token=private['token']))
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[stage]=mesh
            reports[stage]=inspect_mesh(mesh,stage in ('shell','smooth'))
            reports[stage]['feature']=finite_feature_checks(client,stage,mesh)
            if stage=='border':
                retained=[]
                for key,face in meshes['colors']['faces'].items():
                    ps=[meshes['colors']['vertices'][str(v)] for v in face['vertices']]
                    if all(-7<=p[0]<=-5 and -7<=p[1]<=-5 for p in ps):
                        assert mesh['faces'][key]==face
                        assert all(mesh['vertices'][str(v)]==meshes['colors']['vertices'][str(v)] for v in face['vertices'])
                        retained.append(key)
                assert len(retained)==4
                reports[stage]['exact_retained_island_faces']=4
            if stage=='shell':
                source=meshes['outlet'];thickness=program['parameters']['thickness']['value']
                assert len(mesh['vertices'])==2*len(source['vertices'])
                assert len(mesh['faces'])==2*len(source['faces'])+reports['outlet']['boundary_edges']
                # Complete source is a single graph over the 12x12 footprint.
                volume=signed_volume(mesh);assert abs(volume-144*thickness)<1e-4
                reports[stage]['independent_volume']=dict(expected=144*thickness,measured=volume)
            if stage=='smooth':
                inspect_subdivision(meshes['shell'],mesh)
            save(folder/'mesh.json',mesh)
            client.call(dict(command='view',path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb',path=str(folder/'model.glb')))
            exports[stage]=(folder/'model.glb').read_bytes()
            if stage in ('reinforcement','outlet'):
                reports[stage]['recovery'],changed,pole_only,native=recovery(client,folder,mesh,stage)
                for suffix,value in [('regenerated',changed),('pole_only',pole_only),('native_continued',native)]:
                    meshes[stage+'_'+suffix]=value;save(folder/(suffix+'.mesh.json'),value)
                client.call(dict(command='export_glb',path=str(folder/'regenerated.glb')))
                exports[stage+'_regenerated']=(folder/'regenerated.glb').read_bytes()
                if stage=='outlet':
                    derived,derived_exports,derived_reports=derive_from_cage(client,folder,program)
                    for variant,value in derived.items():meshes['derived_'+variant]=value
                    for variant,value in derived_exports.items():exports['derived_'+variant]=value
                    reports[stage]['derived_from_reopened_cage']=derived_reports
            if stage=='smooth':
                assert canonical_mesh(mesh)==canonical_mesh(meshes['derived_baseline'])
                assert exports[stage]==exports['derived_baseline']
            print(f'{output.name}: {stage} verified',flush=True)
        finally:client.close()
    report=dict(backend=caps['backend'],adapter=caps['adapter'],stages=reports,
                limitations='finite represented quad geometry; directional shell separation; no analytic continuity, automatic retopology or performance claim')
    save(output/'report.json',report)
    return meshes,exports,report


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',required=True,type=Path)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--resume-recorded-baselines',type=Path,help='Audit complete recorded baseline stages from the known high-detail native-size rejection, then test native authoring-cage continuation and derived finish')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve()
    path=ROOT/'docs/examples/extended-profiles.jsonl';original=path.read_bytes();program=load_program(path)
    recorded=args.resume_recorded_baselines.resolve() if args.resume_recorded_baselines else None
    inputs=[binary,Path(__file__).resolve(),path]
    if recorded:
        assert (recorded/'program.jsonl').read_bytes()==original
        inputs += [recorded/'executed-driver.py',recorded/'program.jsonl']
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            for stage in STAGES:inputs += [recorded/mode/stage/'mesh.json',recorded/mode/stage/'model.glb']
            y=recorded/mode/'reinforcement'
            inputs += [y/(suffix+'.mesh.json') for suffix in ('pole_only','regenerated','native_continued')]
            inputs += [y/name for name in ('regenerated.glb','before-rejection.native.json','after-rejection.native.json')]
            inputs += [recorded/mode/'smooth/protocol.json']
    hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    (out/'program.jsonl').write_bytes(original)
    (out/'executed-driver.py').write_bytes(Path(__file__).resolve().read_bytes())
    modes=['reference','gpu'] if args.mode=='both' else [args.mode]
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending={mode:pool.submit(resume,binary,out/mode,mode=='reference',program,recorded) if recorded else pool.submit(run,binary,out/mode,mode=='reference',program) for mode in modes}
        results={mode:future.result() for mode,future in pending.items()}
    if args.mode=='both':
        assert results['reference'][0]==results['gpu'][0]
        assert results['reference'][1]==results['gpu'][1]
    assert hashes=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    save(out/'summary.json',dict(status='passed',input_sha256=hashes,command=[sys.executable,*sys.argv],
                                exact_stage_mesh_and_glb_equality=args.mode=='both',
                                resumed_recorded_baselines=str(recorded) if recorded else None,
                                persistence='native authoring cage plus full recipe; no high-detail native bound relaxation',
                                mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
                                glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
                                reports={mode:value[2] for mode,value in results.items()}))
    print(json.dumps(dict(status='passed',output=str(out))))


if __name__=='__main__':main()
