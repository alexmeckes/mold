#!/usr/bin/env python3
"""Verify the frozen courtyard on explicit CPU/actual GPU with current-state recovery."""
import argparse
import copy
import gzip
import hashlib
import json
import math
import re
import shutil
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from environment_courtyard import recipe, IDENTITY
from environment_hillside import ground
from verify_core_primitive_composition import build
from verify_environment_cottage import placed_snapshot, write_view, glb_check, rotate, opened
from verify_planar_offset_modeling import audit

FIXTURE=ROOT/'docs/examples/environment-courtyard/controls.json'
POSITION_TOLERANCE=2e-4
VOLUME_TOLERANCE=.002
AREA_COVERAGE_TOLERANCE=1e-7


def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()


def compress_exact(path):
    """Lossless deterministic compression, retaining the uncompressed byte hash."""
    report=dict(bytes=path.stat().st_size,sha256=sha(path))
    packed=path.with_name(path.name+'.gz')
    with path.open('rb') as source,packed.open('wb') as raw:
        with gzip.GzipFile(filename='',fileobj=raw,mode='wb',mtime=0) as destination:
            shutil.copyfileobj(source,destination)
    assert gzip.decompress(packed.read_bytes())==path.read_bytes()
    path.unlink();report.update(path=packed.name,compressed_bytes=packed.stat().st_size)
    return report


def close_client(client,folder):
    try:client.close()
    finally:
        (folder/'protocol.json').unlink(missing_ok=True)
        if (folder/'protocol.jsonl').exists():compress_exact(folder/'protocol.jsonl')


def signed_area(points):return sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(points,points[1:]+points[:1]))/2


def cross(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])


def clip(subject,target):
    polygon=[p[:2] for p in subject]
    for a,b in zip(target,target[1:]+target[:1]):
        previous=polygon;polygon=[]
        for p,q in zip(previous,previous[1:]+previous[:1]):
            dp,dq=cross(a,b,p),cross(a,b,q)
            if dp>=0:polygon.append(p)
            if (dp>=0)!=(dq>=0):
                fraction=dp/(dp-dq);polygon.append([p[i]+fraction*(q[i]-p[i]) for i in range(2)])
    return polygon


def plane_height(triangle,point):
    a,b,c=triangle;denominator=cross(a,b,c)
    assert denominator>0
    u=cross(a,point,c)/denominator;v=cross(a,b,point)/denominator
    return a[2]+u*(b[2]-a[2])+v*(c[2]-a[2])


def part_instance(resolved,name):
    instance=next(i for i in resolved['instances'] if i['part']==name)
    return resolved['parts'][name],instance['frame']


def points(part,frame):
    return {k:[a+b for a,b in zip(rotate(frame['rotation'],p),frame['translation'])] for k,p in part['mesh']['vertices'].items()}


def upward(part,frame):
    vertices=points(part,frame);triangles=[]
    for face in part['mesh']['faces'].values():
        pp=[vertices[str(v)] for v in face['vertices']]
        if signed_area(pp)<=1e-10:continue
        for b,c in zip(pp[1:-1],pp[2:]):triangles.append([pp[0],b,c])
    return triangles


class TerrainOracle:
    """Independent represented-triangle evaluator; buckets only select candidates."""
    def __init__(self,triangles):
        self.triangles=triangles;self.buckets={}
        for index,t in enumerate(triangles):
            for x in range(self.cell(min(p[0] for p in t)),self.cell(max(p[0] for p in t))+1):
                for y in range(self.cell(min(p[1] for p in t)),self.cell(max(p[1] for p in t))+1):
                    self.buckets.setdefault((x,y),set()).add(index)
    @staticmethod
    def cell(x):return math.floor((x+10)/1.25)
    def candidates(self,triangle):
        indices=set()
        for x in range(self.cell(min(p[0] for p in triangle)),self.cell(max(p[0] for p in triangle))+1):
            for y in range(self.cell(min(p[1] for p in triangle)),self.cell(max(p[1] for p in triangle))+1):
                indices.update(self.buckets.get((x,y),()))
        return [self.triangles[i] for i in sorted(indices)]
    def sample(self,x,y):
        hits=[]
        for t in self.candidates([[x,y],[x,y]]):
            if min(cross(a,b,[x,y]) for a,b in zip(t,t[1:]+t[:1]))>=-1e-10:
                hits.append(plane_height(t,[x,y]))
        assert hits,('oracle target miss',x,y)
        assert max(hits)-min(hits)<POSITION_TOLERANCE,('oracle multiple layers',x,y,hits)
        return hits[0]


def conforming_approach(triangles,terrain,offset):
    """Overlay every represented triangle pair; affine error extrema are at overlay corners."""
    worst=0.;witnesses=0;worst_coverage=0.
    for triangle in triangles:
        covered=0.
        for target in terrain.candidates(triangle):
            polygon=clip(triangle,target)
            if len(polygon)<3 or signed_area(polygon)<=1e-12:continue
            covered+=signed_area(polygon)
            for p in polygon:
                error=abs(plane_height(triangle,p)-plane_height(target,p)-offset)
                worst=max(worst,error);witnesses+=1
        coverage=abs(covered-signed_area(triangle));worst_coverage=max(worst_coverage,coverage)
        assert coverage<AREA_COVERAGE_TOLERANCE,('approach overlay coverage',coverage)
    assert witnesses and worst<POSITION_TOLERANCE,('approach overlay height',worst)
    return dict(overlay_corner_witnesses=witnesses,max_height_error=worst,max_area_coverage_error=worst_coverage,
                scope='Represented piecewise-linear approach against represented graded terrain; all overlay corners audited')


def network_expected_area(params):
    nodes=params['nodes']
    if params['junction'] is None:
        # Frozen 90-degree fillet: straight trapezoids plus sampled annular sectors.
        assert len(nodes)==3 and nodes[1]['turn']['radius']==1.25
        radius=nodes[1]['turn']['radius'];segments=nodes[1]['turn']['segments'];width=nodes[1]['width']
        first=math.dist(nodes[0]['point'],nodes[1]['point'])-radius
        last=math.dist(nodes[1]['point'],nodes[2]['point'])-radius
        return first*(nodes[0]['width']+width)/2+last*(nodes[2]['width']+width)/2+radius*width*segments*math.sin(math.pi/(2*segments))
    center=nodes[0];radius=params['junction']['radius'];ports=[];arms=0.
    for leaf in nodes[1:]:
        dx,dy=[b-a for a,b in zip(center['point'],leaf['point'])];length=math.hypot(dx,dy);dx/=length;dy/=length
        x,y=[a+radius*b for a,b in zip(center['point'],[dx,dy])];w=center['width']/2
        ports.append((math.atan2(dy,dx),[[x+dy*w,y-dx*w],[x-dy*w,y+dx*w]]))
        arms+=(length-radius)*(center['width']+leaf['width'])/2
    ring=[p for _,port in sorted(ports) for p in port]
    return arms+signed_area(ring)


def profile_witnesses(params):
    center=params['nodes'][0];radius=params['junction']['radius'];out=[(*center['point'],next(k['height'] for k in params['profile'] if k['fraction']==0))]
    for leaf in params['nodes'][1:]:
        dx,dy=[b-a for a,b in zip(center['point'],leaf['point'])];length=math.hypot(dx,dy);normal=[-dy/length,dx/length]
        port=[a+radius*b/length for a,b in zip(center['point'],[dx,dy])]
        for point,width in [(port,center['width']),(leaf['point'],leaf['width'])]:
            for knot in params['profile']:
                out.append((point[0]+normal[0]*width/2*knot['fraction'],point[1]+normal[1]*width/2*knot['fraction'],knot['height']))
    return out


def outline_checks(triangles,outline):
    uses={}
    for t in triangles:
        for a,b in zip(t,t[1:]+t[:1]):
            edge=(tuple(a),tuple(b));uses.setdefault(tuple(sorted(edge)),[]).append(edge)
    boundary=[edges[0] for edges in uses.values() if len(edges)==1]
    assert boundary and all(len(edges) in [1,2] for edges in uses.values())
    def segment_distance(p,a,b):
        dx,dy=b[0]-a[0],b[1]-a[1];length_squared=dx*dx+dy*dy
        fraction=max(0.,min(1.,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/length_squared))
        return math.hypot(p[0]-a[0]-fraction*dx,p[1]-a[1]-fraction*dy)
    segments=list(zip(outline,outline[1:]+outline[:1]));witnesses=[]
    for a,b in boundary:witnesses.extend([a,b,[(a[i]+b[i])/2 for i in range(2)]])
    error=max(min(segment_distance(p,a,b) for a,b in segments) for p in witnesses)
    vertices=[a for a,b in boundary];corner_error=max(min(math.hypot(p[0]-v[0],p[1]-v[1]) for v in vertices) for p in outline)
    assert error<POSITION_TOLERANCE and corner_error<POSITION_TOLERANCE,('foundation authored outline',error,corner_error)
    return dict(boundary_edges=len(boundary),boundary_vertex_midpoint_witnesses=len(witnesses),
                max_authored_segment_distance=error,max_authored_corner_distance=corner_error)


def geometry_checks(spec,resolved):
    controls=spec['controls'];checks=spec['checks'];audits={name:audit(p['mesh']) for name,p in resolved['parts'].items()}
    assert len(audits)==checks['parts']
    assert all(a['boundary_edges']==0 and a['components']==1 and a['euler_characteristic']==2 and a['signed_volume']>0 for a in audits.values())
    terrain_part,terrain_frame=part_instance(resolved,'terrain');terrain_triangles=upward(terrain_part,terrain_frame);oracle=TerrainOracle(terrain_triangles)
    terrain_vertices=points(terrain_part,terrain_frame);frozen=controls['terrain'];fixed=0
    for iy in range(17):
        for ix in range(17):
            x,y=-10+ix*1.25,-10+iy*1.25
            if abs(x)<=6 and abs(y)<=5:continue
            expected=[x,y,frozen['heights'][iy*17+ix]]
            assert expected in terrain_vertices.values(),('outside source coordinate changed',expected)
            fixed+=1
    inner=controls['grade']['footprint'];pad_error=0.;pad_witnesses=0;pad_covered_area=0.
    max_displacement=max(abs(p[2]-ground(frozen,p[0],p[1])) for t in terrain_triangles for p in t)
    assert max_displacement<=controls['grade']['max_displacement']
    for t in terrain_triangles:
        polygon=clip(t,inner)
        if len(polygon)<3 or signed_area(polygon)<=1e-12:continue
        pad_covered_area+=signed_area(polygon)
        for p in polygon:
            pad_error=max(pad_error,abs(plane_height(t,p)-checks['pad_height']));pad_witnesses+=1
    assert pad_witnesses and pad_error<POSITION_TOLERANCE
    assert abs(pad_covered_area-signed_area(inner))<AREA_COVERAGE_TOLERANCE,(pad_covered_area,signed_area(inner))
    # The source-boundary bottom remains a horizontal plane, independently checked.
    assert min(p[2] for p in terrain_vertices.values())==-1
    foundation_part,foundation_frame=part_instance(resolved,'courtyard_foundation');foundation_points=list(points(foundation_part,foundation_frame).values())
    foundation_error=max(min(abs(p[2]-checks['floor']),abs(p[2]-checks['pad_height'])) for p in foundation_points)
    assert foundation_error<POSITION_TOLERANCE
    foundation_outline=outline_checks(upward(foundation_part,foundation_frame),controls['foundation']['footprint'])
    foundation_area=signed_area(controls['foundation']['footprint']);expected_volume=foundation_area*.5
    assert abs(audits['courtyard_foundation']['signed_volume']-expected_volume)<VOLUME_TOLERANCE
    network_checks={}
    for name,thickness,offset in [('approach',.12,.1),('drainage',.08,.1)]:
        part,frame=part_instance(resolved,name);pp=list(points(part,frame).values());top=upward(part,frame)
        area=network_expected_area(checks[name]);volume=area*thickness
        assert abs(audits[name]['signed_volume']-volume)<VOLUME_TOLERANCE,(name,audits[name]['signed_volume'],volume)
        rings={}
        for p in pp:rings.setdefault(tuple(p[:2]),[]).append(p[2])
        assert all(len(v)==2 and abs(max(v)-min(v)-thickness)<POSITION_TOLERANCE for v in rings.values()),name
        report=dict(expected_footprint_area=area,expected_volume=volume,vertical_thickness=thickness,paired_columns=len(rings))
        if name=='approach':report['terrain_overlay']=conforming_approach(top,oracle,offset)
        else:
            vertices={tuple(p) for t in top for p in t};errors=[]
            for x,y,height in profile_witnesses(checks[name]):
                actual=min(vertices,key=lambda p:math.hypot(p[0]-x,p[1]-y));xy_error=math.hypot(actual[0]-x,actual[1]-y)
                assert xy_error<POSITION_TOLERANCE,('drain profile XY witness',x,y,actual)
                errors.append(abs(actual[2]-oracle.sample(actual[0],actual[1])-offset-height))
            assert max(errors)<POSITION_TOLERANCE,('drain profile height',max(errors))
            report.update(profile_witnesses=len(errors),max_profile_witness_height_error=max(errors),
                scope='Finite authored center/port/leaf profile witnesses; connected closed topology and volume audited separately')
        network_checks[name]=report
    return dict(part_audits=audits,parts=len(audits),instances=len(resolved['instances']),
        grading=dict(fixed_outside_grid_vertices=fixed,pad_overlay_witnesses=pad_witnesses,max_pad_plane_error=pad_error,pad_covered_area=pad_covered_area,expected_pad_area=signed_area(inner),max_vertex_displacement=max_displacement),
        foundation=dict(footprint_area=foundation_area,expected_volume=expected_volume,max_horizontal_skin_error=foundation_error,outline=foundation_outline,
            scope='Irregular footing entirely inside horizontal graded pad; separate native ridge tests cover nonflat bottoms'),networks=network_checks)


def reopen_current(binary,folder,reference,path,mesh,revision,request,assembly,resolved,retired_count):
    folder.mkdir();client=Client(binary,folder,reference,response_timeout=900,recording_mode='jsonl')
    try:
        client.call(dict(command='load',path=str(path),expected_revision=0))
        inspection=client.call(dict(command='inspect'))
        assert inspection['revision']==revision
        assert not inspection['can_undo'] and not inspection['can_redo']
        assert inspection['history_base_revision']==revision
        assert inspection['retired_request_count']==retired_count>0
        assert client.call(dict(command='get_mesh'))['mesh']==mesh,'Current checkpoint changed mesh positions/topology/attributes/IDs'
        assert client.call(dict(command='assemble',assembly=assembly))['assembly']==resolved
        retired=client.call(request,ok=False)
        assert retired['diagnostic']['code']=='request_retired',retired
        assert 'retired' in retired['error'].lower(),retired
        client.call(dict(command='undo',expected_revision=revision),ok=False)
        client.call(dict(command='redo',expected_revision=revision),ok=False)
        assert client.call(dict(command='inspect'))['revision']==revision
        assert client.call(dict(command='get_mesh'))['mesh']==mesh
        return dict(exact_saved_mesh_and_ids=True,exact_saved_revision=revision,exact_assembly=True,
            retired_request_rejected=True,retired_request_count=retired_count,history_base_revision=revision,undo_redo_unavailable=True,
            history_policy='current_state; historical requests retained as rejection barriers')
    finally:close_client(client,folder)


def run(binary,folder,reference,specs,*,check_geometry=geometry_checks,
        operations=('terrain_grade','terrain_footprint','terrain_network'),request_prefix='courtyard',pose_variants=None):
    folder.mkdir();client=Client(binary,folder,reference,response_timeout=1200,recording_mode='jsonl')
    reports={};meshes={};assemblies={};exports={};revision=0
    try:
        caps=client.call(dict(command='capabilities'))
        assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        client.call(dict(command='schema'))
        for operation in operations:
            description=client.call(dict(command='describe_operation',operation=operation))
            assert description['contract']['constraints']
        client.call(dict(command='describe_command',command_name='save_current'))
        previous=client.call(dict(command='get_mesh'))['mesh']
        for label,spec in specs.items():
            out=folder/label;out.mkdir();print(f'{folder.name}: constructing {label}',flush=True)
            request=build(spec['program'],request_id=request_prefix+'-'+label,revision=revision,replace=revision!=0)
            prepared=client.call(dict(request,command='prepare'))
            assert client.call(dict(command='get_mesh'))['mesh']==previous
            client.call(dict(command='commit',token=prepared['token']));revision+=1
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[label]=mesh
            manifest=spec['assembly'];resolved=client.call(dict(command='assemble',assembly=manifest))['assembly'];assemblies[label]=resolved
            checks=check_geometry(spec,resolved)
            client.call(dict(command='view',path=str(out/'source-viewer.html')))
            source=json.loads(re.search(r'id="mesh-data">(.*?)</script>',(out/'source-viewer.html').read_text(),re.S).group(1))
            glbs={}
            for pose,assembly in (pose_variants(manifest) if pose_variants else [('closed',manifest),('open',opened(manifest))]):
                posed=resolved if pose=='closed' else client.call(dict(command='assemble',assembly=assembly))['assembly']
                write_view(out/f'{pose}-viewer.html',placed_snapshot(source,posed),spec['materials'])
                save(out/f'{pose}.assembly.json',assembly)
                client.call(dict(command='export_assembly_glb',assembly=assembly,options=dict(materials=spec['materials']),path=str(out/f'{pose}.glb')))
                glbs[pose]=glb_check(out/f'{pose}.glb',assembly);exports[label,pose]=(out/f'{pose}.glb').read_bytes()
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            path=out/'editable.native.json';saved_revision=revision
            checkpoint=client.call(dict(command='save_current',path=str(path)))['report']
            assert checkpoint['revision']==revision and checkpoint['history_policy']=='current_state'
            assert not checkpoint['historical_replay_retained']
            assert client.call(dict(command='inspect'))['revision']==revision
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            # Live history and replay remain usable after saving its current-state copy.
            client.call(dict(command='undo',expected_revision=revision));revision+=1
            assert client.call(dict(command='get_mesh'))['mesh']==previous
            client.call(dict(command='redo',expected_revision=revision));revision+=1
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            assert client.call(request)['receipt']['replayed']
            assert client.call(dict(command='inspect'))['revision']==revision
            recovery=reopen_current(binary,out/'reopen-client',reference,path,mesh,saved_revision,request,manifest,resolved,checkpoint['retired_requests'])
            checkpoint.update(file=compress_exact(path),scope='Same save_current policy for both cases; exact mesh/IDs/revision restored, accumulated history intentionally omitted in copy')
            report=dict(checks=checks,checkpoint=checkpoint,recovery=recovery,glb=glbs,
                private_preview_commit=True,live_undo_redo_after_save=True,live_replay_after_save=True)
            save(out/'report.json',report);reports[label]=report
            if label!='baseline':assert mesh!=previous,'Frozen terrain and footprint edit did not regenerate the source'
            previous=mesh;print(f'{folder.name}: {label} passed',flush=True)
        return dict(backend=caps['backend'],adapter=caps.get('adapter'),cases=reports),meshes,assemblies,exports
    finally:close_client(client,folder)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha(binary)
    paths=[Path(__file__).resolve(),FIXTURE]+[ROOT/'scripts'/name for name in [
        'environment_courtyard.py','environment_building.py','test_environment_courtyard.py',
        'check.py','environment_hillside.py','verify_core_primitive_composition.py',
        'verify_environment_cottage.py','verify_planar_offset_modeling.py']]+[ROOT/'crates/mesh-cli/assets/viewer.html']
    hashes={str(p.relative_to(ROOT)):sha(p) for p in paths}
    controls=json.loads(FIXTURE.read_text());specs={name:recipe(c) for name,c in controls.items()}
    save(out/'authored-controls.json',controls)
    for name,spec in specs.items():save(out/f'{name}.recipe.json',spec)
    metadata=dict(binary_sha256=binary_hash,source_sha256=hashes,mode=args.mode,
        position_tolerance=POSITION_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE,
        area_coverage_tolerance=AREA_COVERAGE_TOLERANCE,optimization='paused',
        frozen_before_first_native_request=True,
        checkpoint_policy='save_current for baseline and changed; live history unchanged, restored request IDs retired')
    save(out/'run-metadata.json',metadata)
    modes=['reference','gpu'] if args.mode=='both' else [args.mode];results={};meshes={};assemblies={};exports={}
    try:
        for mode in modes:
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs)
        if len(modes)==2:
            assert meshes['reference']==meshes['gpu'],'Direct mesh coordinates/topology/attributes/IDs differ'
            assert assemblies['reference']==assemblies['gpu'],'Resolved assembly differs'
            assert exports['reference']==exports['gpu'],'Assembly GLB bytes differ'
        assert sha(binary)==binary_hash,'Binary changed during verification'
        assert {str(p.relative_to(ROOT)):sha(p) for p in paths}==hashes,'Frozen source changed during verification'
        summary=dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=len(modes)==2,
            binary_sha256=binary_hash,source_sha256=hashes,checkpoint_policy=metadata['checkpoint_policy'],
            scope='Frozen sampled hillside grade, horizontal-pad irregular footing, variable-width sampled circular approach and raised shared-topology Y drainage; building is existing rigid assembly, not fused site geometry')
        save(out/'summary.json',summary)
        mode='gpu' if 'gpu' in modes else 'reference'
        links=''.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a> ' for case in specs for pose in ['closed','open'])
        (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Graded courtyard</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/closed-viewer.html"></iframe>')
        print(json.dumps(dict(status='passed',output=str(out))),flush=True)
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',error=str(error),binary_sha256=binary_hash,source_sha256=hashes,completed_executors=results))
        raise


if __name__=='__main__':main()
