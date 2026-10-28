#!/usr/bin/env python3
"""Frozen shared curve/profile dependency, analytic geometry and recovery checks."""
import argparse
import copy
import json
import subprocess
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from environment_courtyard import IDENTITY
from verify_environment_courtyard import run, sha, close_client
from verify_planar_offset_modeling import audit, compare_points
from verify_woodland import check_house_unchanged

FIXTURE = ROOT/'docs/examples/reusable-curves-profiles/program.json'
TOLERANCE = 2e-4
PARTS = [('tube_a', 16, 'z', True), ('tube_b', 32, 'y', True),
         ('solid_a', 48, 'z', False), ('unrelated', 64, 'y', False)]


def recipe(width, length):
    program = json.loads(FIXTURE.read_text())
    program['parameters']['width']['value'] = width
    program['parameters']['length']['value'] = length
    parts = [dict(name=n, selection=n+'.faces', pivot=[0,0,0], sockets={}) for n, *_ in PARTS]
    instances = [dict(name=n, part=n, placement=dict(kind='frame', frame=dict(translation=[0,0,0],rotation=IDENTITY))) for n, *_ in PARTS]
    return dict(program=program, assembly=dict(parts=parts,instances=instances),
                materials={'0':dict(base_color=[.35,.65,.8,1],metallic=0,roughness=.7,double_sided=False)},
                controls=dict(width=width,length=length))


def geometry_checks(spec, resolved):
    width, length = (spec['controls'][k] for k in ('width','length'))
    reports = {}
    for name, offset, axis, hollow in PARTS:
        mesh = resolved['parts'][name]['mesh']; report = audit(mesh)
        assert report['components']==1 and report['boundary_edges']==0
        size = [width,1] if hollow else [.5,.75]
        extent = length if axis=='z' else 3
        expected = []
        # Independent polynomial station evaluation and fixed straight-path frame.
        for i in range(7):
            t=i/6
            distance=3*(1-t)**2*t+6*(1-t)*t*t+extent*t**3 if axis=='z' else 3*t
            for sx,sy in ([size]+([[.5,.5]] if hollow else [])):
                for x,y in [(-sx/2,-sy/2),(sx/2,-sy/2),(sx/2,sy/2),(-sx/2,sy/2)]:
                    expected.append([offset+x,y,distance] if axis=='z' else [offset+x,distance,-y])
        report['max_authored_station_error'] = compare_points(mesh,expected,TOLERANCE)
        perturbed=copy.deepcopy(mesh)
        next(iter(perturbed['vertices'].values()))[0]+=0.01
        try:compare_points(perturbed,expected,TOLERANCE)
        except AssertionError:report['negative_section_calibration_rejected']=True
        else:raise AssertionError('section oracle accepted a 0.01 displacement')
        volume=(size[0]*size[1]-(.25 if hollow else 0))*extent
        assert abs(report['signed_volume']-volume)<=TOLERANCE,(name,report['signed_volume'],volume)
        report['expected_volume']=volume
        reports[name]=report
    return reports


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args(); out=fresh_output(args.out); binary=args.binary.resolve()
    specs={'baseline':recipe(1,3),'changed':recipe(1.25,4)}
    paths=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/reusable-curves-profiles','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines()
    hashes={p:sha(ROOT/p) for p in paths if (ROOT/p).is_file()}; binary_hash=sha(binary)
    save(out/'authored-controls.json',{k:s['controls'] for k,s in specs.items()})
    for k,s in specs.items():save(out/f'{k}.recipe.json',s)
    save(out/'run-metadata.json',dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_volume_tolerance=TOLERANCE))
    results={}; meshes={}; assemblies={}; exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            diagnostic_folder=out/(mode+'-diagnostic'); diagnostic_folder.mkdir()
            client=Client(binary,diagnostic_folder,mode=='reference',recording_mode='jsonl')
            try:
                before=client.call(dict(command='get_mesh'))['mesh']
                diagnostics={}
                for label,spec in specs.items():
                    response=client.call(dict(command='inspect_program_curve',program=spec['program'],name='rail_a'))
                    assert response['published'] is False and response['executor']=='cpu_diagnostic'
                    samples=response['report']['samples']; assert len(samples)==7
                    length=spec['controls']['length']
                    for i,sample in enumerate(samples):
                        t=i/6;u=1-t
                        # Preserve the published f64 Bernstein evaluation order for exact
                        # diagnostics; independent geometry uses its fixed metric bound.
                        expected=u*u*u*0.+3.*u*u*t*1.+3.*u*t*t*2.+t*t*t*length
                        assert sample['position']==[0.,0.,expected]
                        assert sample['tangent']==[0.,0.,1.]
                        assert sample['span_index']==0 and sample['sample_index']==i
                    assert response['report']['sampled_length']==length
                    diagnostics[label]=response
                assert client.call(dict(command='get_mesh'))['mesh']==before
                save(diagnostic_folder/'report.json',diagnostics)
            finally:close_client(client,diagnostic_folder)
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['define_curve','define_profile','sweep_resources','append_profile_resource'],request_prefix='reusable-resources',pose_variants=lambda a:[('full',a)])
            results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
            for name in ['tube_a','tube_b','solid_a']:
                assert results[mode]['cases']['baseline']['checks'][name]['expected_volume']!=results[mode]['cases']['changed']['checks'][name]['expected_volume']
        paired=len(results)==2
        if paired:
            assert meshes['reference']==meshes['gpu']
            assert assemblies['reference']==assemblies['gpu']
            assert exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash
        assert {p:sha(ROOT/p) for p in hashes}==hashes,'Frozen source changed during verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired))
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',error=str(error),completed_executors=results));raise


if __name__=='__main__':main()
