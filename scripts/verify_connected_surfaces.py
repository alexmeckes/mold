#!/usr/bin/env python3
"""Frozen connected canopy, quad shell and variable gutter acceptance checks."""
import argparse
import copy
import json
import math
import subprocess
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from connected_surface_canopy import recipe, PARTS
from verify_rail_guided_surfaces import plus,minus,mul,cross,dot,unit,at_distance,rails,roof_rows,mesh_triangles,surface_area,signed_volume
from verify_environment_courtyard import run,sha,close_client
from verify_planar_offset_modeling import audit,compare_points
from verify_woodland import check_frame,check_house_unchanged
from verify_core_primitive_composition import build

POSITION_TOLERANCE=2e-5
AREA_TOLERANCE=2e-4
VOLUME_TOLERANCE=2e-5
THICKNESS_TOLERANCE=8e-7
DISTANCES=[0,1.5,3,4.5,6]

def canopy_sheet(c):
    rows=roof_rows(dict(c,arch=0))
    for row in rows:
        right=row[-1]
        row.extend([[right[0]+.2,right[1],right[2]-c['fascia_drop']],[right[0]+.2+c['lip_width'],right[1],right[2]-c['fascia_drop']]])
    points=[p for row in rows for p in row];faces=[]
    for i in range(4):
        for j in range(6):
            a=i*7+j;b=a+1;d=a+7;cc=d+1
            # The attached bridge begins at the downstream roof endpoint.
            faces.append([d,a,b,cc] if j==4 else [a,b,cc,d])
    return points,faces

def quad_triangles(points,faces):
    return [(points[f[a]],points[f[b]],points[f[c]]) for f in faces for a,b,c in [(0,1,2),(0,2,3)]]

def shell(points,faces,thickness):
    normals=[[0.,0.,0.] for _ in points];uses={}
    for f in faces:
        for a,b,c in [(f[0],f[1],f[2]),(f[0],f[2],f[3])]:
            n=cross(minus(points[b],points[a]),minus(points[c],points[a]))
            for v in [a,b,c]:normals[v]=plus(normals[v],n)
        for a,b in zip(f,f[1:]+f[:1]):uses.setdefault(tuple(sorted((a,b))),[]).append((a,b))
    normals=[unit(n) for n in normals]
    n=len(points);paired=points+[minus(p,mul(normal,thickness)) for p,normal in zip(points,normals)]
    output=[f[:] for f in faces]+[[f[0]+n,f[3]+n,f[2]+n,f[1]+n] for f in faces]
    output.extend([[b,a,a+n,b+n] for edges in uses.values() if len(edges)==1 for a,b in edges])
    return paired,output,normals,uses

def gutter(c):
    path=rails(c,-1);rows=[]
    for i,d in enumerate(DISTANCES):
        remaining=d
        for j,(a,b) in enumerate(zip(path,path[1:])):
            length=math.dist(a,b)
            if remaining<length or j==len(path)-2:break
            remaining-=length
        t=unit(minus(b,a));x=unit(cross([0,0,1],t));y=cross(t,x)
        prefix='gutter_start' if i==0 else 'gutter_end';w=c[prefix+'_width'];depth=c[prefix+'_depth'];center=at_distance(path,d)
        rows.append([plus(plus(center,mul(x,u)),mul(y,v)) for u,v in [(-w/2,0),(-w/2,-depth),(w/2,-depth),(w/2,0)]])
    points=[p for row in rows for p in row];faces=[[i*4+j,i*4+j+1,(i+1)*4+j+1,(i+1)*4+j] for i in range(4) for j in range(3)]
    return points,faces

def unrelated():
    points=[[x,y,z] for x in [0,1] for y,z in [[-.15,-.15],[.15,-.15],[.15,.15],[-.15,.15]]]
    return points,[[0,3,2,1],[4,5,6,7]]+[[i,(i+1)%4,(i+1)%4+4,i+4] for i in range(4)]

def expected_geometry(c,name):
    if name=='roof':
        p,f=canopy_sheet(c);p,f,_,_=shell(p,f,c['roof_thickness']);return p,f
    if name=='gutter':return gutter(c)
    return unrelated()

def thickness_measurement(mesh,c,stage):
    """Measure both represented skins against independently paired f64 targets."""
    base,sourcefaces=canopy_sheet(c);expected,_,normals,_=shell(base,sourcefaces,c['roof_thickness'])
    actual=mesh['vertices'];worst=-1.;witness=None
    for index,(a,b,n) in enumerate(zip(expected[:35],expected[35:],normals)):
        ta=[a[0]+stage,a[1],a[2]];tb=[b[0]+stage,b[1],b[2]]
        aid,qa=min(actual.items(),key=lambda pair:math.dist(pair[1],ta));bid,qb=min(actual.items(),key=lambda pair:math.dist(pair[1],tb))
        measured=dot(minus(qa,qb),n);residual=abs(measured-c['roof_thickness'])
        if residual>worst:
            worst=residual;witness=dict(pair_index=index,front_vertex=aid,back_vertex=bid,front=qa,back=qb,normal=n,measured_normal_thickness=measured,authored_thickness=c['roof_thickness'],expected_front=ta,expected_back=tb)
    return dict(maximum_paired_normal_thickness_residual=worst,thickness_tolerance=THICKNESS_TOLERANCE,thickness_passed=worst<=THICKNESS_TOLERANCE,worst_witness=witness)

def shell_diagnostics(binary,folder,reference,specs):
    """Retain both controls and both stages, including construction rejection.

    This diagnostic never replaces the full workflow's frozen acceptance gates.
    Each case starts in a fresh client, so rejection cannot contaminate another.
    """
    folder.mkdir();reports={}
    for label,spec in specs.items():
        reports[label]={}
        for phase,stage in [('before_stage',0),('after_stage',16)]:
            output=folder/(label+'-'+phase);output.mkdir()
            client=Client(binary,output,reference,recording_mode='jsonl')
            program=copy.deepcopy(spec['program']);index=next(i for i,s in enumerate(program['steps']) if s['name']=='roof_stage')
            program['steps']=program['steps'][:index+(phase=='after_stage')]
            try:
                response=client.call(dict(command='capabilities'))
                try:client.call(build(program,request_id='shell-diagnostic-'+label+'-'+phase))
                except AssertionError as error:
                    reports[label][phase]=dict(status='construction_rejected',error=str(error),backend=response)
                    assert not client.call(dict(command='get_mesh'))['mesh']['vertices']
                else:
                    mesh=client.call(dict(command='get_mesh'))['mesh'];report=thickness_measurement(mesh,spec['controls'],stage)
                    p,f=expected_geometry(spec['controls'],'roof');expected=[[v[0]+stage,v[1],v[2]] for v in p]
                    report.update(status='constructed',topology=audit(mesh),surface_area=surface_area(mesh_triangles(mesh)),signed_volume=signed_volume(mesh_triangles(mesh)))
                    report['expected_surface_area']=surface_area(quad_triangles(p,f));report['expected_volume']=signed_volume(quad_triangles(p,f))
                    try:report['maximum_position_error']=compare_points(mesh,expected,POSITION_TOLERANCE);report['position_passed']=True
                    except AssertionError as error:report.update(position_passed=False,position_error=str(error))
                    report['area_passed']=abs(report['surface_area']-report['expected_surface_area'])<=AREA_TOLERANCE
                    report['volume_passed']=abs(report['signed_volume']-report['expected_volume'])<=VOLUME_TOLERANCE
                    save(output/'mesh.json',mesh);reports[label][phase]=report
            finally:close_client(client,output)
            save(folder/'report.json',reports)
    return reports

def geometry_checks(spec,resolved):
    c=spec['controls'];reports={}
    assert set(resolved['parts'])==set(PARTS)
    frames={i['name']:i['placement']['frame'] for i in spec['assembly']['instances']}
    assert len(resolved['instances'])==3
    for instance in resolved['instances']:check_frame(instance['frame'],frames[instance['name']])
    for i,name in enumerate(PARTS,1):
        mesh=resolved['parts'][name]['mesh'];report=audit(mesh);p,f=expected_geometry(c,name);expected=[[v[0]+16*i,v[1],v[2]] for v in p]
        report['max_position_error']=compare_points(mesh,expected,POSITION_TOLERANCE)
        assert report['components']==1
        expected_area=surface_area(quad_triangles(p,f));actual_area=surface_area(mesh_triangles(mesh))
        assert abs(actual_area-expected_area)<=AREA_TOLERANCE,(name,actual_area,expected_area)
        report.update(expected_surface_area=expected_area,surface_area=actual_area,area_error=abs(actual_area-expected_area))
        if name=='gutter':
            assert report['boundary_edges']==14 and report['boundary_loops']==1 and report['euler_characteristic']==1
            assert len(mesh['faces'])==12 and all(len(face['vertices'])==4 for face in mesh['faces'].values())
            report.pop('signed_volume');report['open_sheet']=True
        else:
            assert report['boundary_edges']==0 and report['euler_characteristic']==2
            expected_volume=signed_volume(quad_triangles(p,f));actual_volume=signed_volume(mesh_triangles(mesh))
            assert expected_volume>0 and abs(actual_volume-expected_volume)<=VOLUME_TOLERANCE,(name,actual_volume,expected_volume)
            report.update(expected_volume=expected_volume,signed_volume=actual_volume,volume_error=abs(actual_volume-expected_volume))
        if name=='roof':
            assert report['counts']==[70,136,68]
            thickness=thickness_measurement(mesh,c,16)
            assert thickness['thickness_passed'],('paired normal thickness',thickness['maximum_paired_normal_thickness_residual'])
            report.update(thickness)
        bad=copy.deepcopy(mesh);next(iter(bad['vertices'].values()))[0]+=.01
        try:compare_points(bad,expected,POSITION_TOLERANCE)
        except AssertionError:report['negative_displacement_calibration_rejected']=True
        else:raise AssertionError('oracle accepted displacement')
        reports[name]=report
    return reports

def attachment_checks(binary,folder,reference,specs):
    folder.mkdir();reports={}
    for label,spec in specs.items():
        output=folder/label;output.mkdir();client=Client(binary,output,reference,recording_mode='jsonl')
        try:
            program=copy.deepcopy(spec['program']);index=next(i for i,s in enumerate(program['steps']) if s['name']=='roof');program['steps']=program['steps'][:index]
            before=copy.deepcopy(program);before['steps']=before['steps'][:-1]
            client.call(build(before,request_id='attachment-before-'+label))
            source=client.call(dict(command='get_mesh'))['mesh']
            client.call(dict(command='apply',request_id='attachment-'+label,expected_revision=1,commands=[dict(command='bake_program'),dict(command='apply_to_selection',name='roof_sheet.edges.right',operation=dict(kind='attached_chain_loft',second='lip_sheet.edges.left',params=dict(sections=[],segments_per_span=1)),output_prefix='fascia')]))
            mesh=client.call(dict(command='get_mesh'))['mesh'];report=audit(mesh)
            for field in ['vertices','edges','faces']:
                for entity,value in source[field].items():assert mesh[field][entity]==value,('source field changed',field,entity)
            for field,value in source.get('game_attributes',{}).items():
                for entity,attributes in value.items():assert mesh['game_attributes'][field][entity]==attributes
            report['source_vertices_edges_faces_and_attributes_preserved']=True
            assert report['counts']==[35,58,24] and report['components']==1 and report['boundary_edges']==20
            base,faces=canopy_sheet(spec['controls']);report['max_position_error']=compare_points(mesh,base,POSITION_TOLERANCE)
            # Source roof/lip entities survive the welding operation; all four shared chains have two owners.
            incidence={}
            for f in mesh['faces'].values():
                for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1]):incidence[tuple(sorted((a,b)))]=incidence.get(tuple(sorted((a,b))),0)+1
            witnesses=0
            for e in mesh['edges'].values():
                ps=[mesh['vertices'][str(v)] for v in e['vertices']]
                if all(any(math.dist(p,q)<POSITION_TOLERANCE for row in range(5) for q in [base[row*7+4],base[row*7+5]]) for p in ps) and ps[0][1]!=ps[1][1]:
                    assert incidence[tuple(sorted(e['vertices']))]==2;witnesses+=1
            assert witnesses==8
            report['welded_boundary_edges_with_two_owners']=witnesses;reports[label]=report
            save(folder/'report.json',reports)
        finally:close_client(client,output)
    return reports

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both');args=parser.parse_args()
    out=fresh_output(args.out);binary=args.binary.resolve();specs={'baseline':recipe(),'changed':recipe(True)}
    paths=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/connected-surfaces','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines();hashes={p:sha(ROOT/p) for p in paths if (ROOT/p).is_file()};binary_hash=sha(binary)
    save(out/'run-metadata.json',dict(source_sha256=hashes,binary_sha256=binary_hash,optimization='paused',frozen_before_first_native_request=True,position_tolerance=POSITION_TOLERANCE,area_tolerance=AREA_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE,thickness_tolerance=THICKNESS_TOLERANCE))
    for n,s in specs.items():save(out/f'{n}.recipe.json',s)
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            diagnostics=shell_diagnostics(binary,out/(mode+'-shell-diagnostic'),mode=='reference',specs)
            attachment=attachment_checks(binary,out/(mode+'-attachment'),mode=='reference',specs)
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=['two_rail_sweep','attached_chain_loft','quad_shell','variable_open_sweep'],request_prefix='connected-surfaces',pose_variants=lambda a:[('full',a)])
            results[mode]['shell_diagnostics']=diagnostics;results[mode]['attachment']=attachment;results[mode]['unrelated_unchanged']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],{'unrelated'})
        paired=len(results)==2
        if paired:assert meshes['reference']==meshes['gpu'] and assemblies['reference']==assemblies['gpu'] and exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash and {p:sha(ROOT/p) for p in hashes}==hashes
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,scope='Connected quad roof/fascia/lip shell; variable open gutter; independent f64 vertex, area, volume, thickness and topology audits; no structural or collision claim'))
    except BaseException as error:save(out/'summary.json',dict(status='failed',error=str(error),completed_executors=results));raise

if __name__=='__main__':main()
