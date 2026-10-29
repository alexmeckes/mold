#!/usr/bin/env python3
"""Verify unshelled connected primitives separately from the rejected finished canopy.

The authored fixture, controls, coordinates and acceptance bounds remain unchanged.
This scoped workflow omits the quad shell and does not claim finished-canopy acceptance.
"""
import argparse
import copy
import json
import subprocess
from pathlib import Path
from check import ROOT,fresh_output,save
from connected_surface_canopy import recipe as finished_recipe,union,target,vertices
from verify_connected_surfaces import canopy_sheet,gutter,unrelated,quad_triangles,POSITION_TOLERANCE,AREA_TOLERANCE,VOLUME_TOLERANCE
from verify_rail_guided_surfaces import mesh_triangles,surface_area,signed_volume
from verify_environment_courtyard import run,sha
from verify_planar_offset_modeling import audit,compare_points
from verify_woodland import check_frame,check_house_unchanged

PARTS=['roof_sheet','lip_sheet','fascia','gutter','unrelated']
FAILED_REPORTS=['../connected-surfaces-reference-2/reference-shell-diagnostic/report.json','../connected-surfaces-gpu-2/gpu-shell-diagnostic/report.json']

def recipe(changed=False):
    spec=finished_recipe(changed);steps=spec['program']['steps']
    steps[:]=[s for s in steps if s['name']!='roof']
    stage=next(s for s in steps if s['name']=='roof_stage')
    connected=union([target('roof_sheet','faces',16),target('lip_sheet','faces',4),target('fascia','side_faces',4)],24)
    stage['action']['target']=vertices(connected,35)
    original=spec['assembly'];roof=next(p for p in original['parts'] if p['name']=='roof');roof_instance=next(i for i in original['instances'] if i['name']=='roof')
    parts=[];instances=[]
    for name in PARTS[:3]:
        part=copy.deepcopy(roof);part.update(name=name,selection=name+('.side_faces' if name=='fascia' else '.faces'));parts.append(part)
        instance=copy.deepcopy(roof_instance);instance.update(name=name,part=name);instances.append(instance)
    parts.extend(p for p in original['parts'] if p['name']!='roof');instances.extend(i for i in original['instances'] if i['name']!='roof')
    spec['assembly']=dict(parts=parts,instances=instances)
    return spec

def expected_geometry(c,name):
    if name in PARTS[:3]:
        points,faces=canopy_sheet(c);columns={'roof_sheet':range(4),'fascia':[4],'lip_sheet':[5]}[name]
        chosen=[faces[i*6+j] for i in range(4) for j in columns];used=sorted({v for f in chosen for v in f});mapping={v:i for i,v in enumerate(used)}
        return [points[v] for v in used],[[mapping[v] for v in f] for f in chosen]
    return gutter(c) if name=='gutter' else unrelated()

def geometry_checks(spec,resolved):
    assert set(resolved['parts'])==set(PARTS)
    frames={i['name']:i['placement']['frame'] for i in spec['assembly']['instances']};assert len(resolved['instances'])==5
    for instance in resolved['instances']:check_frame(instance['frame'],frames[instance['name']])
    reports={};expected_counts={'roof_sheet':[25,40,16],'lip_sheet':[10,13,4],'fascia':[10,13,4],'gutter':[20,31,12]}
    for name in PARTS:
        mesh=resolved['parts'][name]['mesh'];report=audit(mesh);points,faces=expected_geometry(spec['controls'],name);stage=32 if name=='gutter' else 48 if name=='unrelated' else 16
        expected=[[p[0]+stage,p[1],p[2]] for p in points]
        report['maximum_position_error']=compare_points(mesh,expected,POSITION_TOLERANCE)
        assert report['components']==1
        expected_area=surface_area(quad_triangles(points,faces));area=surface_area(mesh_triangles(mesh));error=abs(area-expected_area)
        assert error<=AREA_TOLERANCE,(name,'area',error)
        report.update(expected_surface_area=expected_area,surface_area=area,area_error=error)
        if name=='unrelated':
            assert report['boundary_edges']==0 and report['euler_characteristic']==2
            expected_volume=signed_volume(quad_triangles(points,faces));volume=signed_volume(mesh_triangles(mesh))
            assert expected_volume>0 and abs(volume-expected_volume)<=VOLUME_TOLERANCE
            report.update(expected_volume=expected_volume,signed_volume=volume,volume_error=abs(volume-expected_volume))
        else:
            assert report['counts']==expected_counts[name]
            assert report['boundary_loops']==1 and report['euler_characteristic']==1
            expected_boundary=16 if name=='roof_sheet' else 14 if name=='gutter' else 10
            assert report['boundary_edges']==expected_boundary
            assert all(len(f['vertices'])==4 and f.get('quad_diagonal') in ['zero_two','one_three'] for f in mesh['faces'].values())
            report.pop('signed_volume');report['open_sheet']=True
        bad=copy.deepcopy(mesh);next(iter(bad['vertices'].values()))[0]+=.01
        try:compare_points(bad,expected,POSITION_TOLERANCE)
        except AssertionError:report['negative_displacement_calibration_rejected']=True
        else:raise AssertionError('oracle accepted displacement')
        reports[name]=report
    return reports

def calibration():
    """Independent f64 synthetic acceptance and displaced/frame negative controls."""
    import struct
    from test_connected_surfaces import synthetic_mesh
    for changed in [False,True]:
        spec=recipe(changed);parts={}
        for name in PARTS:
            stage=32 if name=='gutter' else 48 if name=='unrelated' else 16
            parts[name]=dict(mesh=synthetic_mesh(*expected_geometry(spec['controls'],name),stage))
        instances=[dict(name=i['name'],frame=copy.deepcopy(i['placement']['frame'])) for i in spec['assembly']['instances']]
        for i in instances:i['frame']['translation']=[struct.unpack('<f',struct.pack('<f',v))[0] for v in i['frame']['translation']]
        resolved=dict(parts=parts,instances=instances);geometry_checks(spec,resolved)
        for name in PARTS:
            bad=copy.deepcopy(resolved);next(iter(bad['parts'][name]['mesh']['vertices'].values()))[0]+=.01
            try:geometry_checks(spec,bad)
            except AssertionError:pass
            else:raise AssertionError(('negative part displacement accepted',name))
        bad=copy.deepcopy(resolved);bad['instances'][0]['frame']['translation'][0]+=.01
        try:geometry_checks(spec,bad)
        except AssertionError:pass
        else:raise AssertionError('negative frame accepted')
    return dict(status='passed',controls=2,part_displacement_rejections=10,frame_rejections=2)

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both');parser.add_argument('--calibrate',action='store_true');args=parser.parse_args()
    calibrated=calibration()
    if args.calibrate:print(json.dumps(calibrated));return
    if not args.out:parser.error('--out is required for native verification')
    out=fresh_output(args.out);binary=args.binary.resolve();specs={'baseline':recipe(),'changed':recipe(True)}
    paths=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/connected-surfaces','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines();hashes={p:sha(ROOT/p) for p in paths if (ROOT/p).is_file()};binary_hash=sha(binary)
    metadata=dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE,calibration=calibrated,full_finished_canopy_acceptance=False,scope='unshelled primitives only')
    save(out/'run-metadata.json',metadata)
    for n,s in specs.items():save(out/f'{n}.recipe.json',s)
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['two_rail_sweep','attached_chain_loft','variable_open_sweep'],request_prefix='connected-surface-primitives',pose_variants=lambda a:[('full',a)])
            results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
        paired=len(results)==2
        if paired:assert meshes['reference']==meshes['gpu'] and assemblies['reference']==assemblies['gpu'] and exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash and {p:sha(ROOT/p) for p in hashes}==hashes
        save(out/'summary.json',dict(status='passed_primitives_only',full_finished_canopy_acceptance=False,finished_canopy_rejection='Baseline .1 and changed .12 quad_shell rejected on CPU and Metal before staging by unchanged local precision guards',failed_finished_canopy_reports=FAILED_REPORTS,executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,source_hashes_verified_after_run=True,scope='Unshelled roof/fascia/lip remain welded in source mesh; assembly splits face groups for viewing. Variable open gutter and unrelated closed component. No thickness or finished-shell acceptance claim.'))
    except BaseException as error:save(out/'summary.json',dict(status='failed_primitives_only',full_finished_canopy_acceptance=False,error=str(error),completed_executors=results,failed_finished_canopy_reports=FAILED_REPORTS));raise

if __name__=='__main__':main()
