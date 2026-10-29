#!/usr/bin/env python3
"""Frozen editable walkway: independent cubic, frame, station and solid oracles."""
import argparse
import copy
import json
import math
import subprocess
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from verify_environment_courtyard import run, sha, close_client
from verify_planar_offset_modeling import audit, compare_points
from verify_woodland import check_house_unchanged, check_frame

FIXTURE = ROOT/'docs/examples/curve-driven-modeling/program.json'
TOLERANCE = 2e-4
PRESENTATION_ROTATION = [[1,0,0],[0,0,-1],[0,1,0]]
PARTS = ['deck','rail_left','rail_before','rail_after','posts_left','posts_right','supports','curb','unrelated']


def recipe(bend, rail_size):
    program=json.loads(FIXTURE.read_text())
    for name,value in [('bend',bend),('rail_size',rail_size)]:program['parameters'][name]['value']=value
    translations=[[0,0,0],[0,.9,-.8],[0,.9,.8],[0,.9,.8],[0,.09,-.8],[0,.09,.8],[0,-.8,0],[3,-.1,bend/2],[0,-1.5,2.5]]
    parts=[dict(name=n,selection=n+'.faces',pivot=[0,0,0],sockets={}) for n in PARTS]
    instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[p[0]-16*(i+1),-p[2],p[1]],rotation=PRESENTATION_ROTATION))) for i,(n,p) in enumerate(zip(PARTS,translations))]
    return dict(program=program,assembly=dict(parts=parts,instances=instances),materials={'0':dict(base_color=[.35,.65,.8,1],metallic=0,roughness=.7,double_sided=False)},controls=dict(bend=bend,rail_size=rail_size))


def cubic(cp,t):
    u=1-t
    return [u**3*a+3*u*u*t*b+3*u*t*t*c+t**3*d for a,b,c,d in zip(*cp)]


def tangent(cp,t):
    u=1-t
    v=[3*(u*u*(b-a)+2*u*t*(c-b)+t*t*(d-c)) for a,b,c,d in zip(*cp)]
    length=math.sqrt(sum(x*x for x in v));return [x/length for x in v]


def walk_samples(bend,start=0,end=1):
    cp=[[0,0,0],[2,0,0],[4,0,bend],[6,0,bend]]
    return [(cubic(cp,start+(end-start)*i/12),tangent(cp,start+(end-start)*i/12)) for i in range(13)]


def rings(samples,depth,width,offset):
    return [[offset+p[0]-y*t[2],p[1]+x,p[2]+y*t[0]] for p,t in samples for x,y in [(-depth/2,-width/2),(depth/2,-width/2),(depth/2,width/2),(-depth/2,width/2)]]


def area(points):
    return sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(points,points[1:]+points[:1]))/2


def sweep_volume(samples,depth,width,closed=False):
    left=[[p[0]-width/2*t[2],p[2]+width/2*t[0]] for p,t in samples]
    right=[[p[0]+width/2*t[2],p[2]-width/2*t[0]] for p,t in samples]
    return depth*(abs(abs(area(left))-abs(area(right))) if closed else abs(area(left+right[::-1])))


def repeat_frames(bend,count=5):
    path=[p for p,_ in walk_samples(bend)]
    lengths=[math.dist(a,b) for a,b in zip(path,path[1:])];total=sum(lengths)
    frames=[]
    for i in range(count):
        distance=.25+(total-.5)*i/(count-1);segment=0;remaining=distance
        while segment<len(lengths)-1 and remaining>=lengths[segment]:remaining-=lengths[segment];segment+=1
        a,b=path[segment:segment+2];t=[(y-x)/lengths[segment] for x,y in zip(a,b)]
        frames.append(([x+remaining*v for x,v in zip(a,t)],t))
    return frames,total


def repeat_points(bend,offset,bottom,top,height,count=5):
    frames,total=repeat_frames(bend,count)
    expected=[]
    for p,t in frames:
        for y,size in [(0,bottom),(height,top)]:
            for u,v in [(-size[0]/2,-size[1]/2),(size[0]/2,-size[1]/2),(size[0]/2,size[1]/2),(-size[0]/2,size[1]/2)]:
                expected.append([offset+p[0]+u*t[0]+v*t[2],y,p[2]+u*t[2]-v*t[0]])
    return expected,total


def closed_samples(program):
    definition=next(s['action'] for s in program['steps'] if s['name']=='curb_path')
    return [(cubic(s['control_points'],i/s['segments']),tangent(s['control_points'],i/s['segments'])) for s in definition['spans'] for i in range(s['segments'])]



def closed_mesh_samples(program):
    # The closed constructor consumes a sampled polyline. Ring tangents bisect
    # adjacent unit chords; this differs from cubic diagnostic derivatives.
    points=[p for p,_ in closed_samples(program)];directions=[]
    for a,b in zip(points,points[1:]+points[:1]):
        length=math.dist(a,b);directions.append([(y-x)/length for x,y in zip(a,b)])
    samples=[]
    for i,p in enumerate(points):
        direction=[a+b for a,b in zip(directions[i-1],directions[i])]
        length=math.sqrt(sum(x*x for x in direction));samples.append((p,[x/length for x in direction]))
    return samples


def geometry_checks(spec,resolved):
    bend,size=(spec['controls'][k] for k in ['bend','rail_size']);reports={}
    expected_frames={i['name']:i['placement']['frame'] for i in spec['assembly']['instances']}
    assert len(resolved['instances'])==len(PARTS)
    for instance in resolved['instances']:
        frame=instance['frame'];check_frame(frame,expected_frames[instance['name']])
        assert frame['rotation']==PRESENTATION_ROTATION
        # Direct world-coordinate projection of source Y (vertical) to model Z.
        assert [row[1] for row in frame['rotation']]==[0,0,1]
        assert [row[2] for row in frame['rotation']]==[0,-1,0]
    for i,name in enumerate(PARTS,1):
        mesh=resolved['parts'][name]['mesh'];report=audit(mesh);offset=16*i
        assert report['boundary_edges']==0 and report['signed_volume']>0
        count=4 if name=='posts_right' else 5
        assert report['components']==(count if name.startswith('posts') or name=='supports' else 1)
        if name in ['deck','rail_left','rail_before','rail_after','unrelated','curb']:
            depth,width=(.15,1.4) if name=='deck' else (.2,.3) if name=='unrelated' else (.12,.1) if name=='curb' else (size,size)
            samples=closed_mesh_samples(spec['program']) if name=='curb' else [([i/2,0,0],[1,0,0]) for i in range(7)] if name=='unrelated' else walk_samples(bend,0,.4) if name=='rail_before' else walk_samples(bend,.6,1) if name=='rail_after' else walk_samples(bend)
            expected=rings(samples,depth,width,offset);volume=sweep_volume(samples,depth,width,name=='curb')
            assert report['euler_characteristic']==(0 if name=='curb' else 2)
        else:
            bottom,top,height=([.28,.34],[.14,.18],.7) if name=='supports' else ([.08,.12],[.08,.12],.8)
            expected,total=repeat_points(bend,offset,bottom,top,height,count)
            # Exact integral of the product of two affine section dimensions.
            du,dv=top[0]-bottom[0],top[1]-bottom[1]
            volume=count*height*(bottom[0]*bottom[1]+(bottom[0]*dv+bottom[1]*du)/2+du*dv/3)
            report.update(sampled_path_length=total,repeat_spacing=(total-.5)/(count-1),transport_up=[0,1,0],copies=count)
            assert report['euler_characteristic']==2*count
        report['max_station_section_frame_error']=compare_points(mesh,expected,TOLERANCE)
        assert abs(report['signed_volume']-volume)<=TOLERANCE,(name,report['signed_volume'],volume)
        report.update(expected_volume=volume,volume_error=abs(report['signed_volume']-volume),source_up='Y',assembly_up='Z',nearest_f32_presentation_frame_checked=True)
        perturbed=copy.deepcopy(mesh);next(iter(perturbed['vertices'].values()))[0]+=.01
        try:compare_points(perturbed,expected,TOLERANCE)
        except AssertionError:report['negative_displacement_calibration_rejected']=True
        else:raise AssertionError('oracle accepted .01 displacement')
        reports[name]=report
    # A fixed longitudinal opening check against actual repeated-post vertices.
    # This is a one-axis gate for this planar fixture, not general collision proof.
    right=resolved['parts']['posts_right']['mesh']['vertices'].values()
    xs=[p[0]-96 for p in right]
    assert all(x<2.4 or x>3.6 for x in xs),'post obstructs authored rail opening'
    clearance=min(min(abs(x-2.4),abs(x-3.6)) for x in xs)
    assert clearance>=.2,clearance
    reports['posts_right']['opening_longitudinal_clearance']=clearance
    deck_top=max(p[1] for p in resolved['parts']['deck']['mesh']['vertices'].values())
    post_bottom=min(p[1] for p in resolved['parts']['posts_left']['mesh']['vertices'].values())+.09
    support_top=max(p[1] for p in resolved['parts']['supports']['mesh']['vertices'].values())-.8
    deck_bottom=min(p[1] for p in resolved['parts']['deck']['mesh']['vertices'].values())
    assert abs(post_bottom-deck_top-.015)<=TOLERANCE
    assert abs(deck_bottom-support_top-.025)<=TOLERANCE
    reports['deck']['sampled_post_vertical_gap']=post_bottom-deck_top
    reports['supports']['sampled_deck_vertical_gap']=deck_bottom-support_top
    return reports



def diagnostic_checks(binary,folder,reference,specs):
    folder.mkdir();client=Client(binary,folder,reference,recording_mode='jsonl');reports={}
    try:
        before=client.call(dict(command='get_mesh'))['mesh']
        for label,spec in specs.items():
            bend=spec['controls']['bend'];cases={
                'walk_path':walk_samples(bend),
                'opening_before':walk_samples(bend,0,.4),
                'opening_after':walk_samples(bend,.6,1),
                'opening_reverse':[(p,[-x for x in t]) for p,t in walk_samples(bend,.6,1)[::-1]],
                'curb_path':closed_samples(spec['program'])}
            reports[label]={}
            for name,expected in cases.items():
                response=client.call(dict(command='inspect_program_curve',program=spec['program'],name=name))
                assert response['published'] is False and response['executor']=='cpu_diagnostic'
                report=response['report'];assert report['closed']==(name=='curb_path')
                assert len(report['samples'])==len(expected)
                error=max(abs(a-b) for sample,(point,tangent_) in zip(report['samples'],expected) for actual,wanted in [(sample['position'],point),(sample['tangent'],tangent_)] for a,b in zip(actual,wanted))
                assert error<=1e-12,(name,error)
                points=[p for p,_ in expected];pairs=list(zip(points,points[1:]))
                if name=='curb_path':pairs.append((points[-1],points[0]))
                expected_length=sum(math.dist(a,b) for a,b in pairs)
                assert abs(report['sampled_length']-expected_length)<=1e-12
                reports[label][name]=dict(max_f64_position_tangent_error=error,response=response)
        assert client.call(dict(command='get_mesh'))['mesh']==before
        save(folder/'report.json',reports)
    finally:close_client(client,folder)


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();specs={'baseline':recipe(1,.06),'changed':recipe(1.4,.075)}
    paths=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/curve-driven-modeling','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines();hashes={p:sha(ROOT/p) for p in paths if (ROOT/p).is_file()};binary_hash=sha(binary)
    save(out/'authored-controls.json',{k:s['controls'] for k,s in specs.items()})
    for k,s in specs.items():save(out/f'{k}.recipe.json',s)
    save(out/'run-metadata.json',dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_volume_tolerance=TOLERANCE))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            diagnostic_checks(binary,out/(mode+'-diagnostic'),mode=='reference',specs)
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['derive_curve','closed_sweep_resources','curve_repeat_resource','loft_resources'],request_prefix='curve-driven',pose_variants=lambda a:[('full',a)])
            for label in specs:
                viewer=out/mode/label/'full-viewer.html'
                viewer.write_text(viewer.read_text().replace('Cottage environment · assembled parts','Curve-driven walkway · assembled parts'))
            results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
            for name in PARTS:
                if name not in ['unrelated','curb']:
                    before=assemblies[mode]['baseline']['parts'][name]['mesh']['vertices']
                    after=assemblies[mode]['changed']['parts'][name]['mesh']['vertices']
                    assert sorted(before.values())!=sorted(after.values()),('dependent geometry unchanged',name)
        paired=len(results)==2
        if paired:assert meshes['reference']==meshes['gpu'] and assemblies['reference']==assemblies['gpu'] and exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash;assert {p:sha(ROOT/p) for p in hashes}==hashes,'Frozen source changed during verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,scope='Separate sampled walkway components; no welded contact, collision, continuous-curve or visual acceptance claim'))
    except BaseException as error:save(out/'summary.json',dict(status='failed',error=str(error),completed_executors=results));raise

if __name__=='__main__':main()
