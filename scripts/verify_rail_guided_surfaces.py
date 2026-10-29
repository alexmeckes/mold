#!/usr/bin/env python3
"""Frozen widening sampled canopy, rail-following open gutters and profile-changing support.

Open sheets remain open. Independent f64 geometric expectations audit every vertex,
represented surface area, boundary topology and the separate support's closed volume.
"""
import argparse
import copy
import json
import math
import subprocess
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from verify_environment_courtyard import run, sha, close_client
from verify_planar_offset_modeling import audit, compare_points
from verify_woodland import check_frame, check_house_unchanged

FIXTURE=ROOT/'docs/examples/rail-guided-surfaces/program.json'
PARTS=['roof','gutter_left','gutter_right','beam','unrelated']
POSITION_TOLERANCE=2e-5
AREA_TOLERANCE=2e-4
VOLUME_TOLERANCE=2e-5
IDENTITY=[[1,0,0],[0,1,0],[0,0,1]]
CHANGED=dict(width=5.,curvature=.65,arch=.3,gutter_width=.4,gutter_depth=.22,beam_radius=.2,beam_width=.32,beam_height=.36)

def plus(a,b):return [x+y for x,y in zip(a,b)]
def minus(a,b):return [x-y for x,y in zip(a,b)]
def mul(v,s):return [x*s for x in v]
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def unit(v):return mul(v,1/math.sqrt(dot(v,v)))
def at_distance(points,d):
    for a,b in zip(points,points[1:]):
        length=math.dist(a,b)
        if d<=length:return plus(a,mul(minus(b,a),d/length))
        d-=length
    raise AssertionError('oracle station outside path')

def rails(c,sign):
    return [[sign*c['width']*(.5+.05*i),2*i,z] for i,z in enumerate([0,c['curvature'],c['curvature'],0])]

def ring_tangents(points):
    chord=[unit(minus(b,a)) for a,b in zip(points,points[1:])]
    return [chord[0]]+[unit(plus(a,b)) for a,b in zip(chord,chord[1:])]+[chord[-1]]

def roof_rows(c):
    left=[at_distance(rails(c,-1),d) for d in [0,1.5,3,4.5,6]]
    right=[at_distance(rails(c,1),d) for d in [0,1.5,3,4.5,6]]
    tangent=[unit(plus(a,b)) for a,b in zip(ring_tangents(left),ring_tangents(right))]
    section=[(0,0),(.25,.75),(.5,1),(.75,.75),(1,0)]
    return [[plus(plus(a,mul(minus(b,a),u)),mul([0,-t[2],t[1]],h*c['arch'])) for u,h in section] for a,b,t in zip(left,right,tangent)]

def gutter_rows(c,sign):
    # Each rail lies in a vertical plane: its horizontal lateral unit vector is
    # constant. This gives the transported frame analytically without integration.
    points=rails(c,sign);horizontal=unit([sign*c['width']*.05,2,0]);x=[-horizontal[1],horizontal[0],0]
    tangent=ring_tangents(points)
    section=[(-.5,0),(-.5,-1),(.5,-1),(.5,0)]
    return [[plus(plus(p,mul(x,u*c['gutter_width'])),mul(cross(t,x),v*c['gutter_depth'])) for u,v in section] for p,t in zip(points,tangent)]

def sampled_rectangle(w,h):
    return [[-w/2,-h/2],[0,-h/2],[w/2,-h/2],[w/2,0],[w/2,h/2],[0,h/2],[-w/2,h/2],[-w/2,0]]

def beam_rows(c):
    # Path-loft station frames are outgoing segment frames, including exact knots.
    path=[[0,0,0],[0,0,1.5],[.1,0,3]]
    circle=[[c['beam_radius']*math.cos(2*math.pi*i/8),c['beam_radius']*math.sin(2*math.pi*i/8)] for i in range(8)]
    circle=circle[5:]+circle[:5]
    rectangle=sampled_rectangle(c['beam_width'],c['beam_height'])
    rows=[]
    for d,section in [(0,circle),(1.5,rectangle),(3,rectangle)]:
        center=at_distance(path,d);t=[0,0,1] if d<1.5 else unit([.1,0,1.5]);x=[t[2],0,-t[0]]
        rows.append([[center[0]+u*x[0],v,center[2]+u*x[2]] for u,v in section])
    return rows

def triangles(rows,closed=False):
    out=[];n=len(rows[0])
    for a,b in zip(rows,rows[1:]):
        for i in range(n if closed else n-1):
            j=(i+1)%n;out.extend([(a[i],a[j],b[j]),(a[i],b[j],b[i])])
    if closed:
        for ring,reverse in [(rows[0],True),(rows[-1],False)]:
            for i in range(1,n-1):
                t=(ring[0],ring[i],ring[i+1]);out.append(t[::-1] if reverse else t)
    return out

def surface_area(tris):return sum(math.sqrt(dot(n,n))/2 for a,b,c in tris for n in [cross(minus(b,a),minus(c,a))])
def signed_volume(tris):return sum(dot(a,cross(b,c))/6 for a,b,c in tris)
def mesh_triangles(mesh):
    for f in mesh['faces'].values():
        points=[mesh['vertices'][str(v)] for v in f['vertices']]
        if len(points)==4 and f.get('quad_diagonal')=='one_three':
            yield tuple(points[i] for i in [0,1,3]);yield tuple(points[i] for i in [1,2,3])
        else:
            for i in range(1,len(points)-1):yield points[0],points[i],points[i+1]

def recipe(changed=False):
    program=json.loads(FIXTURE.read_text())
    if changed:
        for n,v in CHANGED.items():program['parameters'][n]['value']=v
    c={n:p['value'] for n,p in program['parameters'].items()}
    beam_end=at_distance([[0,0,0],[0,0,1.5],[.1,0,3]],3)
    beam_place=minus([-c['width']/2,0,3],beam_end)
    positions=[[0,0,3],[0,0,3],[0,0,3],beam_place,[4,0,.15]]
    parts=[dict(name=n,selection=n+'.faces',pivot=[0,0,0],sockets={}) for n in PARTS]
    instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[p[0]-16*i,p[1],p[2]],rotation=IDENTITY))) for i,(n,p) in enumerate(zip(PARTS,positions),1)]
    colors=[[.3,.55,.68,1],[.65,.7,.73,1],[.55,.32,.15,1],[.25,.3,.34,1]]
    materials={str(i):dict(base_color=color,metallic=.3 if i==1 else 0,roughness=.6,double_sided=i in [0,1]) for i,color in enumerate(colors)}
    return dict(program=program,assembly=dict(parts=parts,instances=instances),materials=materials,controls=c)

def support_anchor_check(mesh,frame,expected_anchor):
    # This fixture has exactly two eight-corner planar caps, while every side
    # face has four corners. The outgoing path progresses in +Z, so the cap
    # with the greater measured local centroid Z is the last cap. No generated
    # IDs or expected endpoint positions participate in the measurement.
    caps=[]
    for face in mesh['faces'].values():
        if len(face['vertices'])==8 and not face.get('hole_starts'):
            points=[mesh['vertices'][str(v)] for v in face['vertices']]
            caps.append([sum(p[k] for p in points)/len(points) for k in range(3)])
    assert len(caps)==2,('expected two eight-corner support caps',len(caps))
    local_centroid=max(caps,key=lambda p:p[2])
    world_centroid=[sum(a*b for a,b in zip(row,local_centroid))+offset for row,offset in zip(frame['rotation'],frame['translation'])]
    error=math.dist(world_centroid,expected_anchor)
    assert error<POSITION_TOLERANCE,('measured support cap centroid misses anchor',world_centroid,expected_anchor,error)
    return dict(support_centroid_anchor_error=error,measured_support_cap_centroid=world_centroid,expected_support_anchor=expected_anchor)

def geometry_checks(spec,resolved):
    c=spec['controls'];reports={};expected_frames={i['name']:i['placement']['frame'] for i in spec['assembly']['instances']}
    assert set(resolved['parts'])==set(PARTS)
    assert len(resolved['instances'])==len(PARTS) and {i['name'] for i in resolved['instances']}==set(PARTS)
    for instance in resolved['instances']:check_frame(instance['frame'],expected_frames[instance['name']])
    for i,name in enumerate(PARTS,1):
        mesh=resolved['parts'][name]['mesh'];report=audit(mesh)
        if name=='roof':rows=roof_rows(c);closed=False
        elif name.startswith('gutter'):rows=gutter_rows(c,-1 if name=='gutter_left' else 1);closed=False
        elif name=='beam':rows=beam_rows(c);closed=True
        else:rows=[[[x,y,z] for y,z in [[-.15,-.15],[.15,-.15],[.15,.15],[-.15,.15]]] for x in [0,1]];closed=True
        expected=[[p[0]+16*i,p[1],p[2]] for row in rows for p in row]
        report['max_position_error']=compare_points(mesh,expected,POSITION_TOLERANCE)
        assert report['components']==1
        if closed:
            assert report['boundary_edges']==0 and report['euler_characteristic']==2
            expected_volume=signed_volume(triangles(rows,True))
            assert expected_volume>0 and abs(report['signed_volume']-expected_volume)<=VOLUME_TOLERANCE,(name,report,expected_volume)
            report.update(expected_volume=expected_volume,volume_error=abs(report['signed_volume']-expected_volume))
        else:
            expected_boundary=2*(len(rows)+len(rows[0])-2)
            assert report['boundary_edges']==expected_boundary and report['boundary_loops']==1 and report['euler_characteristic']==1
            assert all(len(f['vertices'])==3 for f in mesh['faces'].values())
            expected_area=surface_area(triangles(rows));actual_area=surface_area(mesh_triangles(mesh))
            assert abs(actual_area-expected_area)<=AREA_TOLERANCE,(name,actual_area,expected_area)
            report.update(expected_surface_area=expected_area,surface_area=actual_area,area_error=abs(actual_area-expected_area),open_sheet=True)
            # Signed volume of an uncapped sheet is origin dependent and is not a solid measurement.
            report.pop('signed_volume')
        perturbed=copy.deepcopy(mesh);next(iter(perturbed['vertices'].values()))[0]+=.01
        try:compare_points(perturbed,expected,POSITION_TOLERANCE)
        except AssertionError:report['negative_displacement_calibration_rejected']=True
        else:raise AssertionError('oracle accepted .01 vertex displacement')
        reports[name]=report
    # Measure the actual represented cap after applying the actual assembly frame.
    support=next(i for i in resolved['instances'] if i['name']=='beam')['frame']
    reports['beam'].update(support_anchor_check(resolved['parts']['beam']['mesh'],support,[-c['width']/2,0,3]))
    return reports

def diagnostic_checks(binary,folder,reference,specs):
    folder.mkdir();client=Client(binary,folder,reference,recording_mode='jsonl');reports={}
    try:
        before=client.call(dict(command='get_mesh'))['mesh']
        for label,spec in specs.items():
            reports[label]={}
            for sign,name in [(-1,'left_rail'),(1,'right_rail')]:
                response=client.call(dict(command='inspect_program_path',program=spec['program'],name=name,distances=[0,1.5,3,4.5,6]))
                assert response['published'] is False and response['executor']=='cpu_diagnostic'
                expected=rails(spec['controls'],sign);report=response['report'];assert report['points']==expected
                for sample,d in zip(report['samples'],[0,1.5,3,4.5,6]):assert math.dist(sample['position'],at_distance(expected,d))<1e-12
                reports[label][name]=response
        assert client.call(dict(command='get_mesh'))['mesh']==before
        save(folder/'report.json',reports)
    finally:close_client(client,folder)

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();specs={'baseline':recipe(),'changed':recipe(True)}
    paths=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/rail-guided-surfaces','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines()
    hashes={p:sha(ROOT/p) for p in paths if (ROOT/p).is_file()};binary_hash=sha(binary)
    save(out/'authored-controls.json',{n:s['controls'] for n,s in specs.items()})
    for n,s in specs.items():save(out/f'{n}.recipe.json',s)
    save(out/'run-metadata.json',dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            diagnostic_checks(binary,out/(mode+'-diagnostic'),mode=='reference',specs)
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['resample_profile','path_loft_resources','two_rail_sweep_resources','open_section_sweep_resources'],request_prefix='rail-guided-surfaces',pose_variants=lambda a:[('full',a)])
            results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
            for name in PARTS[:-1]:assert sorted(assemblies[mode]['baseline']['parts'][name]['mesh']['vertices'].values())!=sorted(assemblies[mode]['changed']['parts'][name]['mesh']['vertices'].values()),name
        paired=len(results)==2
        if paired:assert meshes['reference']==meshes['gpu'] and assemblies['reference']==assemblies['gpu'] and exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash;assert {p:sha(ROOT/p) for p in hashes}==hashes,'Frozen source changed during verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,scope='Sampled widening canopy and open rail-following gutters; independently closed profile-changing support. Separate assembly components, sampled positions/areas/volume and centroid anchor; no welded/collision/structural or analytic surface claim'))
    except BaseException as error:save(out/'summary.json',dict(status='failed',error=str(error),completed_executors=results));raise

if __name__=='__main__':main()
