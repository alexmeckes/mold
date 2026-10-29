#!/usr/bin/env python3
"""Frozen sampled corridor, distance opening, circular conduit and ribbed bent panel."""
import argparse
import copy
import json
import math
import struct
import subprocess
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from verify_environment_courtyard import run, sha, close_client
from verify_planar_offset_modeling import audit, compare_points
from verify_woodland import check_house_unchanged, check_frame

FIXTURE=ROOT/'docs/examples/path-shaping/program.json'
POSITION_TOLERANCE=2e-4
VOLUME_TOLERANCE=2e-4
PATH_TOLERANCE=1e-12
PARTS=['left','before','after','conduit','panel','unrelated']
PANEL_SECTION=[[-.25,0],[.25,0],[.25,.05],[.08,.05],[.08,.12],[-.08,.12],[-.08,.05],[-.25,.05]]
IDENTITY=[[1,0,0],[0,1,0],[0,0,1]]

def f32(x):return struct.unpack('<f',struct.pack('<f',x))[0]
def unit(v):
    n=math.sqrt(sum(x*x for x in v));return [x/n for x in v]
def plus(a,b):return [x+y for x,y in zip(a,b)]
def minus(a,b):return [x-y for x,y in zip(a,b)]
def scale(v,s):return [x*s for x in v]
def area(p):return sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(p,p[1:]+p[:1]))/2

def rounded(radius):
    # Exact circular center and angle landmarks, independently of engine fillet code.
    return [[0,0,0]]+[[4-radius+radius*math.cos(-math.pi/2+i*math.pi/16),radius+radius*math.sin(-math.pi/2+i*math.pi/16),0] for i in range(9)]+[[4,4,0]]

def offset(points,d):
    directions=[unit(minus(b,a)) for a,b in zip(points,points[1:])]
    normals=[[-v[1],v[0],0] for v in directions]
    result=[plus(points[0],scale(normals[0],d))]
    for i,p in enumerate(points[1:-1],1):
        # Intersection of n.previous . (x-p)=d and n.next . (x-p)=d.
        a,b=normals[i-1],normals[i];det=a[0]*b[1]-a[1]*b[0]
        displacement=[d*(b[1]-a[1])/det,d*(a[0]-b[0])/det,0]
        result.append(plus(p,displacement))
    result.append(plus(points[-1],scale(normals[-1],d)));return result

def at_distance(points,distance,outgoing=False):
    at=0.
    for i,(a,b) in enumerate(zip(points,points[1:])):
        n=math.dist(a,b);end=at+n
        if distance<end or (distance==end and not outgoing) or i==len(points)-2:
            t=unit(minus(b,a));return plus(a,scale(t,distance-at)),t
        at=end
    raise AssertionError('outside path')

def length(points):return sum(math.dist(a,b) for a,b in zip(points,points[1:]))
def split(points,distance):
    p,_=at_distance(points,distance);before=[points[0]];after=[];at=0.
    for a,b in zip(points,points[1:]):
        at+=math.dist(a,b)
        if at<distance:before.append(b)
        elif at>distance:after.append(b)
    return before+[p],[p]+after

def paths(radius,width):
    center=rounded(radius);right=offset(center,-.25)
    return dict(rounded=center,left_path=offset(center,.25),right_path=right,opening_before=split(right,1.5-width/2)[0],opening_after=split(right,1.5+width/2)[1])

def sweep_rings(points,section,staging=0):
    # Actual consumer boundary is f32; frame math is f64 over these represented stations.
    p=[[f32(x) for x in q] for q in points]
    directions=[unit(minus(b,a)) for a,b in zip(p,p[1:])]
    tangents=[directions[0]]+[unit(plus(a,b)) for a,b in zip(directions,directions[1:])]+[directions[-1]]
    result=[]
    for q,t in zip(p,tangents):
        for lateral,z in section:
            lateral,z=f32(lateral),f32(z)
            result.append([staging+q[0]-lateral*t[1],q[1]+lateral*t[0],q[2]+z])
    return result

def rectangle(w,h):return [[-w/2,-h/2],[w/2,-h/2],[w/2,h/2],[-w/2,h/2]]
def panel_points(center,staging=0):
    total=length(center);result=[]
    for i in range(25):
        p,t=at_distance(center,(i*.25)/6*total,outgoing=True)
        for lateral,z in PANEL_SECTION:
            lateral,z=f32(lateral),f32(z)
            result.append([staging+p[0]-lateral*t[1],p[1]+lateral*t[0],z])
    return result

def volume_from_rings(points,section_count):
    # Independent closed-shell divergence integral; planar XY footprints extruded in Z.
    rings=[points[i:i+section_count] for i in range(0,len(points),section_count)]
    triangles=[]
    for a,b in zip(rings,rings[1:]):
        for j in range(section_count):
            k=(j+1)%section_count
            triangles.extend([(a[j],a[k],b[k]),(a[j],b[k],b[j])])
    for ring,reverse in [(rings[0],True),(rings[-1],False)]:
        # Signed fan integration also handles the concave stepped cap.
        for i in range(1,section_count-1):
            triangle=(ring[0],ring[i],ring[i+1]);triangles.append(triangle[::-1] if reverse else triangle)
    return abs(sum(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]) for a,b,c in triangles)/6)

def recipe(radius,width):
    program=json.loads(FIXTURE.read_text())
    for n,v in [('radius',radius),('opening_width',width)]:program['parameters'][n]['value']=v
    parts=[dict(name=n,selection=('panel.target' if n=='panel' else n+'.faces'),pivot=[0,0,0],sockets={}) for n in PARTS]
    # Separate component stages are removed only by authored assembly placement.
    positions=[[0,0,.4],[0,0,.4],[0,0,.4],[0,0,.2],[0,0,0],[0,2,0]]
    instances=[dict(name=n,part=n,placement=dict(kind='frame',frame=dict(translation=[p[0]-16*i,p[1],p[2]],rotation=IDENTITY))) for i,(n,p) in enumerate(zip(PARTS,positions),1)]
    materials={'0':dict(base_color=[.3,.55,.7,1],metallic=0,roughness=.7,double_sided=False),'1':dict(base_color=[.75,.5,.2,1],metallic=.3,roughness=.6,double_sided=False)}
    return dict(program=program,assembly=dict(parts=parts,instances=instances),materials=materials,controls=dict(radius=radius,opening_width=width))

def geometry_checks(spec,resolved):
    radius,width=(spec['controls'][n] for n in ['radius','opening_width']);p=paths(radius,width);reports={}
    assert len(resolved['instances'])==len(PARTS)
    expected_frames={i['name']:i['placement']['frame'] for i in spec['assembly']['instances']}
    for instance in resolved['instances']:check_frame(instance['frame'],expected_frames[instance['name']])
    for i,name in enumerate(PARTS,1):
        mesh=resolved['parts'][name]['mesh'];report=audit(mesh)
        if name=='panel':expected=panel_points(p['rounded'],16*i);n=8
        else:
            path=p[dict(left='left_path',before='opening_before',after='opening_after',conduit='rounded').get(name,'rounded')] if name!='unrelated' else [[0,0,0],[1,0,0]]
            section=rectangle(.12,.12) if name=='conduit' else rectangle(.2,.3) if name=='unrelated' else rectangle(.07,.07)
            expected=sweep_rings(path,section,16*i);n=4
        assert report['components']==1 and report['boundary_edges']==0 and report['euler_characteristic']==2
        assert report['signed_volume']>0
        report['max_position_error']=compare_points(mesh,expected,POSITION_TOLERANCE)
        expected_volume=volume_from_rings(expected,n)
        assert abs(report['signed_volume']-expected_volume)<=VOLUME_TOLERANCE,(name,report,expected_volume)
        report.update(expected_volume=expected_volume,volume_error=abs(report['signed_volume']-expected_volume))
        if name=='panel':
            assert report['counts']==[200,594,396]
            assert all(len(f['vertices'])==3 and f['material']==1 for f in mesh['faces'].values())
            assert max(q[2] for q in mesh['vertices'].values())-min(q[2] for q in mesh['vertices'].values())>=.11999
            report['rib_height']=.12;report['all_source_details_preserved_by_per_vertex_oracle']=True
        perturbed=copy.deepcopy(mesh);next(iter(perturbed['vertices'].values()))[0]+=.01
        try:compare_points(perturbed,expected,POSITION_TOLERANCE)
        except AssertionError:report['negative_displacement_calibration_rejected']=True
        else:raise AssertionError('oracle accepted .01 displacement')
        reports[name]=report
    # This opening lies on the first straight segment: exact physical chord stations.
    before=resolved['parts']['before']['mesh']['vertices'].values();after=resolved['parts']['after']['mesh']['vertices'].values()
    opening=min(q[0]-48 for q in after)-max(q[0]-32 for q in before)
    assert abs(opening-width)<=POSITION_TOLERANCE
    reports['before']['measured_opening_width']=opening
    # Independent world-Z extrema gate for these identity-oriented components.
    # This establishes sampled vertical separation, not general collision clearance.
    actual_frames={i['name']:i['frame'] for i in resolved['instances']}
    def world_z_extrema(name):
        frame=actual_frames[name]
        values=[sum(a*b for a,b in zip(frame['rotation'][2],point))+frame['translation'][2]
                for point in resolved['parts'][name]['mesh']['vertices'].values()]
        return min(values),max(values)
    conduit_bottom=world_z_extrema('conduit')[0]
    rib_top=world_z_extrema('panel')[1]
    gap=conduit_bottom-rib_top
    assert abs(gap-.02)<=POSITION_TOLERANCE,('sampled conduit/rib vertical gap',gap)
    reports['conduit']['sampled_world_z_rib_gap']=gap
    return reports

def diagnostic_checks(binary,folder,reference,specs):
    folder.mkdir();client=Client(binary,folder,reference,recording_mode='jsonl');reports={}
    try:
        before=client.call(dict(command='get_mesh'))['mesh']
        for label,spec in specs.items():
            expected=paths(spec['controls']['radius'],spec['controls']['opening_width']);reports[label]={}
            for name,points in expected.items():
                distances=[0.,.5]
                response=client.call(dict(command='inspect_program_path',program=spec['program'],name=name,distances=distances))
                assert response['published'] is False and response['executor']=='cpu_diagnostic'
                report=response['report'];assert len(report['points'])==len(points)
                error=max(abs(a-b) for p,q in zip(report['points'],points) for a,b in zip(p,q))
                assert error<=PATH_TOLERANCE,(name,error)
                assert abs(report['length']-length(points))<=PATH_TOLERANCE
                for station,d in zip(report['samples'],distances):
                    q,t=at_distance(points,d)
                    assert max(abs(a-b) for a,b in zip(station['position'],q))<=PATH_TOLERANCE
                    assert max(abs(a-b) for a,b in zip(station['tangent'],t))<=PATH_TOLERANCE
                reports[label][name]=dict(max_f64_error=error,response=response)
        assert client.call(dict(command='get_mesh'))['mesh']==before
        save(folder/'report.json',reports)
    finally:close_client(client,folder)

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();specs={'baseline':recipe(.75,.6),'changed':recipe(1.,1.)}
    paths_=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/path-shaping','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines();hashes={p:sha(ROOT/p) for p in paths_ if (ROOT/p).is_file()};binary_hash=sha(binary)
    save(out/'authored-controls.json',{k:s['controls'] for k,s in specs.items()})
    for k,s in specs.items():save(out/f'{k}.recipe.json',s)
    save(out/'run-metadata.json',dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_tolerance=POSITION_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE,path_tolerance=PATH_TOLERANCE))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            diagnostic_checks(binary,out/(mode+'-diagnostic'),mode=='reference',specs)
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['define_path','derive_path','join_paths','sweep_path_resources','path_deform'],request_prefix='path-shaping',pose_variants=lambda a:[('full',a)])
            results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
            for name in PARTS[:-1]:assert sorted(assemblies[mode]['baseline']['parts'][name]['mesh']['vertices'].values())!=sorted(assemblies[mode]['changed']['parts'][name]['mesh']['vertices'].values()),name
        paired=len(results)==2
        if paired:assert meshes['reference']==meshes['gpu'] and assemblies['reference']==assemblies['gpu'] and exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash;assert {p:sha(ROOT/p) for p in hashes}==hashes,'Frozen source changed during verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,scope='Separate sampled corridor components and topology-preserving ribbed panel deformation; no collision, weld, continuous offset or visual acceptance claim'))
    except BaseException as error:save(out/'summary.json',dict(status='failed',error=str(error),completed_executors=results));raise

if __name__=='__main__':main()
