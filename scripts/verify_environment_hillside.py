#!/usr/bin/env python3
"""Retain frozen hillside regeneration, native support and explicit CPU/Metal comparison."""
import argparse
import copy
import hashlib
import json
import re
import shutil
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from environment_hillside import recipe, ground, IDENTITY, rectangle_range
from verify_core_primitive_composition import build
from verify_environment_cottage import opened, placed_snapshot, write_view, glb_check, rotate
from verify_planar_offset_modeling import audit
from verify_connected_bevels import canonical_mesh

CASES=json.loads((ROOT/'docs/examples/environment-hillside/controls.json').read_text())
POSITION_TOLERANCE=2e-4
SUPPORT_MAX_GAP=.18


def points(part,frame):
    return [[a+b for a,b in zip(rotate(frame['rotation'],p),frame['translation'])] for p in part['mesh']['vertices'].values()]


def support_trees(client,spec):
    assembly=copy.deepcopy(spec['assembly'])
    local=client.call(dict(command='assemble',assembly=assembly))['assembly']
    reports={}
    for name,xy in zip(spec['checks']['tree_names'],spec['checks']['tree_sites']):
        # Actual assembled root-mesh vertices, including their finite tube profile.
        samples=[]
        for inst in local['instances']:
            if inst['name'].startswith(name+'_root_'):
                samples += [p for p in points(local['parts'][inst['part']],inst['frame']) if p[2] <= .06]
        assert 3<=len(samples)<=256,len(samples)
        report=client.call(dict(command='inspect_surface_support',target_selection='terrain.top',params=dict(
            points=samples,xy=[xy[0]-64,xy[1]],yaw=0,orientation='align_surface',embedding=0,
            max_gap=SUPPORT_MAX_GAP,max_distance=1)))['report']
        assert report['passed'],report
        rotation=[[report['axes'][j][i] for j in range(3)] for i in range(3)]
        translation=[report['translation'][0]+64,report['translation'][1],report['translation'][2]]
        for inst in assembly['instances']:
            if not inst['name'].startswith(name+'_'):continue
            f=inst['placement']['frame'];old=f['rotation']
            f['translation']=[a+b for a,b in zip(rotate(rotation,f['translation']),translation)]
            f['rotation']=[[sum(rotation[i][k]*old[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
        reports[name]=dict(report=report,local_samples=samples,world_rotation=rotation,world_translation=translation)
    return assembly,reports


def tree_clearance(client,assembly):
    shell_parts={'cottage_side_wall','cottage_back_wall','cottage_front_lower','cottage_outer_pier',
                 'cottage_inner_pier','cottage_front_lintel','cottage_gable_half','cottage_roof_slope'}
    shell=[i['name'] for i in assembly['instances'] if i['part'] in shell_parts]
    trees=[i['name'] for i in assembly['instances'] if i['name'].startswith(('a_','b_','c_'))]
    pairs=[dict(first=a,second=b,minimum_clearance=.01) for a in trees for b in shell]
    reports=[]
    for start in range(0,len(pairs),64):
        reports.append(client.call(dict(command='inspect_assembly_clearance',assembly=assembly,
            params=dict(pairs=pairs[start:start+64])))['report'])
    assert all(r['all_clear'] for r in reports),[p for r in reports for p in r['pairs'] if not p['clearance_pass']]
    return dict(minimum_clearance=.01,pairs=len(pairs),chunks=reports,all_clear=True)


def geometry_checks(spec,resolved,support):
    c=spec['controls'];floor=spec['checks']['floor']
    audits={name:audit(p['mesh']) for name,p in resolved['parts'].items()}
    assert all(p['boundary_edges']==0 and p['signed_volume']>0 for p in audits.values())
    conform={}
    for part_name,offset,kind in [('cottage_foundation',0,'bottom'),('path',.08,'top'),('terrain',0,'top')]:
        inst=next(i for i in resolved['instances'] if i['part']==part_name)
        part=resolved['parts'][part_name];mesh=part['mesh'];frame=inst['frame'];errors=[];vertices=set();faces=0
        for face in mesh['faces'].values():
            pp=[[a+b for a,b in zip(rotate(frame['rotation'],mesh['vertices'][str(v)]),frame['translation'])] for v in face['vertices']]
            # Select geometric downward underside / upward top; sides have zero XY area.
            area=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(pp,pp[1:]+pp[:1]))/2
            if (kind=='top' and area<=1e-9) or (kind=='bottom' and area>=-1e-9):continue
            # Foundation top faces are upward, so its negative-area faces are precisely underside triangles.
            faces+=1
            probes=pp+[[sum(p[j] for p in pp)/len(pp) for j in range(3)]]
            for p in probes:errors.append(abs(p[2]-ground(c,p[0],p[1])-offset))
            vertices.update(face['vertices'])
        assert errors and max(errors)<POSITION_TOLERANCE,(part_name,max(errors,default=None))
        if part_name=='terrain':assert faces==640
        if part_name=='cottage_foundation':assert faces==40
        conform[part_name]=dict(faces=faces,vertices=len(vertices),max_vertex_centroid_error=max(errors))
    foundation=next(i for i in resolved['instances'] if i['part']=='cottage_foundation')
    fpoints=points(resolved['parts']['cottage_foundation'],foundation['frame'])
    assert abs(max(p[2] for p in fpoints)-floor)<POSITION_TOLERANCE
    support_checks={}
    for name,data in support.items():
        rootpoints=[];all_rootpoints=[]
        for inst in resolved['instances']:
            if inst['name'].startswith(name+'_root_'):
                localpart=resolved['parts'][inst['part']]
                # Match the exact sampled original local vertices, preserving ID order.
                original=next(i for i in spec['assembly']['instances'] if i['name']==inst['name'])['placement']['frame']
                pp=points(localpart,original);world=points(localpart,inst['frame']);all_rootpoints+=world
                rootpoints += [w for p,w in zip(pp,world) if p[2] <= .06]
        gaps=[p[2]-ground(c,p[0],p[1]) for p in rootpoints]
        all_root_min_gap=min(p[2]-ground(c,p[0],p[1]) for p in all_rootpoints)
        assert all_root_min_gap>=-POSITION_TOLERANCE,(name,all_root_min_gap)
        assert min(gaps)>=-POSITION_TOLERANCE,(name,min(gaps))
        assert max(gaps)<=SUPPORT_MAX_GAP+POSITION_TOLERANCE,(name,max(gaps))
        assert len(gaps)==len(data['local_samples'])
        # Native report contacts refer to staged terrain: undo X staging and compare actual placed mesh samples.
        contact_error=max(max(abs(p[j]-(q['point'][j]+(64 if j==0 else 0))) for j in range(3)) for p,q in zip(rootpoints,data['report']['contacts']))
        assert contact_error<POSITION_TOLERANCE,(name,contact_error)
        support_checks[name]=dict(samples=len(gaps),all_root_vertices=len(all_rootpoints),all_root_vertex_min_gap=all_root_min_gap,min_gap=min(gaps),max_gap=max(gaps),contact_position_error=contact_error)
    # Independent volume integral over the foundation's frozen 5x4 terrain cells.
    foundation_volume=0
    for iy in range(4):
        for ix in range(5):
            x=-2.5+ix*1.25;y=-2.5+iy*1.25
            a,b,d,e=[ground(c,*p) for p in [(x,y),(x+1.25,y),(x,y+1.25),(x+1.25,y+1.25)]]
            foundation_volume += 1.25**2/2*(2*floor-(2*a+b+d+2*e)/3)
    assert abs(audits['cottage_foundation']['signed_volume']-foundation_volume)<.001
    # A symmetric miter ribbon with butt caps has area width*sum(centerline lengths).
    path=spec['checks']['path'];path_area=sum(sum((b[i]-a[i])**2 for i in range(2))**.5 for a,b in zip(path,path[1:]))
    assert abs(audits['path']['signed_volume']-path_area*.12)<.001
    pathmesh=resolved['parts']['path']['mesh'];rings={}
    for p in pathmesh['vertices'].values():rings.setdefault(tuple(p[:2]),[]).append(p[2])
    assert all(len(z)==2 and abs(max(z)-min(z)-.12)<POSITION_TOLERANCE for z in rings.values())
    stair_checks=[]
    for stair in spec['checks']['stairs']:
        inst=next(i for i in resolved['instances'] if i['name']==stair['name'])
        pp=points(resolved['parts'][inst['part']],inst['frame'])
        top=max(p[2] for p in pp);bottom=min(p[2] for p in pp)
        assert abs(top-stair['top'])<POSITION_TOLERANCE
        gmin,gmax=rectangle_range(c,min(p[0] for p in pp),max(p[0] for p in pp),min(p[1] for p in pp),max(p[1] for p in pp))
        assert abs(bottom-(gmin-.03))<POSITION_TOLERANCE
        assert top>gmax
        stair_checks.append(dict(name=stair['name'],top=top,bottom=bottom))
    return dict(expected_foundation_volume=foundation_volume,expected_path_volume=path_area*.12,path_vertical_thickness=.12,part_audits=audits,conforming=conform,support=support_checks,stairs=stair_checks,parts=len(audits),instances=len(resolved['instances']))


def assembly_content(assembly):
    return dict(instances=assembly['instances'],parts={name:dict(mesh=canonical_mesh(p['mesh']),pivot=p['pivot'],sockets=p['sockets']) for name,p in assembly['parts'].items()})


def fresh_checkpoint(binary,folder,reference,spec,label):
    """One publish per checkpoint keeps the existing native 64MiB bound intact."""
    logs=folder/'checkpoint-client';logs.mkdir()
    client=Client(binary,logs,reference,response_timeout=900,recording_mode='jsonl')
    try:
        caps=client.call(dict(command='capabilities'))
        assert (caps['backend']=='explicit-reference')==reference
        request=build(spec['program'],request_id='checkpoint-'+label)
        client.call(request)
        assert client.call(request)['receipt']['replayed']
        path=folder/'editable.native.json'
        client.call(dict(command='save',path=str(path)))
        mesh=client.call(dict(command='get_mesh'))['mesh']
        return dict(path=str(path),bytes=path.stat().st_size,sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                    scope='single-case program and one publish; accumulated replacement history checked live'),mesh
    finally:client.close()


def run(binary,folder,reference,specs,resume_baseline=None):
    folder.mkdir();client=Client(binary,folder,reference,response_timeout=900,recording_mode='jsonl')
    reports={};meshes={};exports={};assemblies={};revision=0;previous=None
    checkpoint_pool=ThreadPoolExecutor(max_workers=1)
    try:
        caps=client.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        client.call(dict(command='schema'))
        client.call(dict(command='describe_command',command_name='inspect_surface_support'))
        client.call(dict(command='describe_operation',operation='terrain_strip'))
        if resume_baseline is not None:
            old_metadata=json.loads((resume_baseline/'run-metadata.json').read_text())
            assert old_metadata['binary_sha256']==hashlib.sha256(binary.read_bytes()).hexdigest(),'Resume binary differs'
            original_spec=json.loads((resume_baseline/'baseline.recipe.json').read_text())
            assert original_spec==json.loads(json.dumps(specs['baseline'])),'Baseline recipe differs from frozen resume witness'
            old=resume_baseline/folder.name/'baseline';target=folder/'baseline'
            shutil.copytree(old,target)
            copied={str(p.relative_to(target)):hashlib.sha256(p.read_bytes()).hexdigest() for p in target.rglob('*') if p.is_file()}
            client.call(dict(command='load',expected_revision=0,path=str(target/'editable.native.json')))
            revision=client.call(dict(command='inspect'))['revision']
            previous=client.call(dict(command='get_mesh'))['mesh'];meshes['baseline']=previous
            manifest=json.loads((target/'closed.assembly.json').read_text())
            assemblies['baseline']=client.call(dict(command='assemble',assembly=manifest))['assembly']
            reports['baseline']=json.loads((target/'report.json').read_text())
            reports['baseline']['checkpoint']=dict(bytes=(target/'editable.native.json').stat().st_size,sha256=copied['editable.native.json'],scope='Reused exact single-case checkpoint; original passed report copied unchanged')
            for pose in ['closed','open']:exports['baseline',pose]=(target/f'{pose}.glb').read_bytes()
            save(target/'baseline-reuse.json',dict(source=str(old),sha256=copied,
                frozen_recipe_sha256=hashlib.sha256((resume_baseline/'baseline.recipe.json').read_bytes()).hexdigest(),
                scope='Exact frozen baseline recipe and immutable previously passed native artifacts'))
            print(f'{folder.name}: reused exact baseline witness',flush=True)
        for label,spec in specs.items():
            if resume_baseline is not None and label=='baseline':continue
            out=folder/label;out.mkdir();print(f'{folder.name}: constructing {label}',flush=True)
            request=build(spec['program'],request_id='hillside-'+label,revision=revision,replace=revision!=0)
            checkpoint_future=checkpoint_pool.submit(fresh_checkpoint,binary,out,reference,spec,label) if previous is not None else None
            prepared=client.call(dict(request,command='prepare'))
            if previous is not None:assert client.call(dict(command='get_mesh'))['mesh']==previous
            client.call(dict(command='commit',token=prepared['token']));revision+=1
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];meshes[label]=mesh
            checkpoint_rejection=None
            if previous is None:
                path=out/'editable.native.json';client.call(dict(command='save',path=str(path)))
                checkpoint=dict(path=str(path),bytes=path.stat().st_size,sha256=hashlib.sha256(path.read_bytes()).hexdigest(),scope='single-case program and one publish')
            else:
                checkpoint_rejection=client.call(dict(command='save',path=str(out/'accumulated-history.native.json')),ok=False)
                assert 'checkpoint exceeds 64 MiB bound' in checkpoint_rejection['error']
                assert checkpoint_rejection['revision']==revision
                assert client.call(dict(command='inspect'))['revision']==revision
                assert client.call(dict(command='get_mesh'))['mesh']==mesh
            assembly,support=support_trees(client,spec);save(out/'support.json',support)
            closed=client.call(dict(command='assemble',assembly=assembly))['assembly'];assemblies[label]=closed
            checks=geometry_checks(spec,closed,support)
            clearance=tree_clearance(client,assembly);save(out/'tree-clearance.json',clearance)
            client.call(dict(command='view',path=str(out/'source-viewer.html')))
            source=json.loads(re.search(r'id="mesh-data">(.*?)</script>',(out/'source-viewer.html').read_text(),re.S).group(1))
            glbs={}
            for pose,manifest in [('closed',assembly),('open',opened(assembly))]:
                resolved=client.call(dict(command='assemble',assembly=manifest))['assembly']
                write_view(out/f'{pose}-viewer.html',placed_snapshot(source,resolved),spec['materials'])
                save(out/f'{pose}.assembly.json',manifest)
                client.call(dict(command='export_assembly_glb',assembly=manifest,options=dict(materials=spec['materials']),path=str(out/f'{pose}.glb')))
                glbs[pose]=glb_check(out/f'{pose}.glb',manifest);exports[label,pose]=(out/f'{pose}.glb').read_bytes()
            assert client.call(dict(command='get_mesh'))['mesh']==mesh
            if previous is not None:
                assert mesh!=previous,'Frozen terrain edit failed to regenerate source'
                client.call(dict(command='undo',expected_revision=revision));revision+=1
                assert client.call(dict(command='get_mesh'))['mesh']==previous
                client.call(dict(command='redo',expected_revision=revision));revision+=1
                assert client.call(dict(command='get_mesh'))['mesh']==mesh
            if checkpoint_future is not None:
                checkpoint,checkpoint_mesh=checkpoint_future.result()
                assert canonical_mesh(checkpoint_mesh)==canonical_mesh(mesh),'Fresh checkpoint geometry differs from live regenerated mesh'
                checkpoint['exact_content_equal']=True
                checkpoint['identity_scope']='Allocation IDs are document-scoped; geometry/topology/attributes compared exactly without rounding'
                assert checkpoint['bytes']<=64*1024*1024
            client.call(dict(command='load',expected_revision=revision,path=str(out/'editable.native.json')))
            revision=client.call(dict(command='inspect'))['revision']
            reopened_mesh=client.call(dict(command='get_mesh'))['mesh']
            assert canonical_mesh(reopened_mesh)==canonical_mesh(mesh)
            reopened=client.call(dict(command='assemble',assembly=assembly))['assembly']
            assert assembly_content(reopened)==assembly_content(closed)
            report=dict(checks=checks,tree_clearance=clearance,checkpoint=checkpoint,accumulated_history_save_rejection=checkpoint_rejection,glb=glbs,private_preview_commit=True,replay=True,native_reopen=True,undo_redo=previous is not None)
            save(out/'report.json',report);reports[label]=report;previous=reopened_mesh;print(f'{folder.name}: {label} passed',flush=True)
        return dict(backend=caps['backend'],adapter=caps.get('adapter'),cases=reports),meshes,exports,assemblies
    finally:
        client.close()
        checkpoint_pool.shutdown(wait=True)


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--resume-baseline',type=Path,help='Read immutable passed baseline artifacts from an earlier output; exact generated recipe must match')
    p.add_argument('--mode',choices=['reference','gpu','both'],default='both');p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');args=p.parse_args()
    out=fresh_output(args.out);binary_hash=hashlib.sha256(args.binary.read_bytes()).hexdigest()
    sources=[Path(__file__).resolve(),ROOT/'scripts/environment_hillside.py',ROOT/'scripts/environment_tree_controls.py',ROOT/'scripts/environment_building.py',ROOT/'docs/examples/environment-hillside/controls.json']
    source_hashes={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sources}
    save(out/'run-metadata.json',dict(binary_sha256=binary_hash,source_sha256=source_hashes,mode=args.mode,position_tolerance=POSITION_TOLERANCE,support_max_gap=SUPPORT_MAX_GAP,resume_baseline=str(args.resume_baseline) if args.resume_baseline else None))
    specs={k:recipe(c) for k,c in CASES.items()}
    save(out/'authored-controls.json',CASES)
    for k,spec in specs.items():save(out/f'{k}.recipe.json',spec)
    modes=['reference','gpu'] if args.mode=='both' else [args.mode];results={};meshes={};exports={};assemblies={}
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending={m:pool.submit(run,args.binary,out/m,m=='reference',specs,args.resume_baseline.resolve() if args.resume_baseline else None) for m in modes}
        for m in modes:results[m],meshes[m],exports[m],assemblies[m]=pending[m].result()
    if len(modes)==2:
        assert meshes['reference']==meshes['gpu'];assert exports['reference']==exports['gpu'];assert assemblies['reference']==assemblies['gpu']
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest()==binary_hash
    sources=[Path(__file__).resolve(),ROOT/'scripts/environment_hillside.py',ROOT/'scripts/environment_tree_controls.py',ROOT/'scripts/environment_building.py',ROOT/'docs/examples/environment-hillside/controls.json']
    assert {str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sources}==source_hashes,'Sources changed during verification'
    summary=dict(status='passed',executors=results,exact_cpu_gpu_agreement=len(modes)==2,binary_sha256=binary_hash,
        source_sha256=source_hashes,position_tolerance=POSITION_TOLERANCE,
        checkpoint_scope='Per-case checkpoints; native 64MiB accumulated-history save rejection verified without changing live state; regeneration undo/redo checked before loading fresh single-case checkpoint',
        baseline_reuse=str(args.resume_baseline) if args.resume_baseline else None,support_max_gap=SUPPORT_MAX_GAP,support_executor='cpu_diagnostic',scope='Frozen sampled triangular terrain; conforming foundation and path; finite sampled root support; overlapping tree junctions are not fused')
    save(out/'summary.json',summary)
    mode='gpu' if 'gpu' in results else 'reference'
    links=''.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a> ' for case in specs for pose in ['closed','open'])
    (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Sampled hillside</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/closed-viewer.html"></iframe>')
    print(json.dumps(dict(status='passed',output=str(out))),flush=True)


if __name__=='__main__':main()
