#!/usr/bin/env python3
"""Frozen original enclosure and independent sampled rounded-detail acceptance.

The original source, wall/height/draft cycle and 2e-6 gates are unchanged.
Circular sections are sampled surfaces; polygon miter joins are not sphere patches.
"""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import shutil
import subprocess
import sys
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import sha256
from verify_planar_offset_modeling import audit, compare_points, fields, signed_area
from verify_precise_feature_stack import (
    canonical_mesh, encoded, mesh_bits, native_snapshot, published_unchanged,
    request_sequence, without_allocator,
)
from verify_precise_profile_solids import CHANGED_STATIONS, export_correspondence, frozen_fixtures, parameters
from verify_precise_solid_detailing import (
    CHECKPOINT_BUDGET, TOLERANCE, base_points, base_volume, bind_boss_targets,
    boss_target_domains, closed_vertex_fans, effective_spec, normal, output_records,
    original_gate, ring, rings, source_feature, source_hashes, specs_for, target,
)
from verify_precise_surface_solids import glb_triangles

CASES = ('rounded-pocket', 'rounded-through', 'rounded-pad', 'enclosure')


def specs(case, changed=False):
    source = specs_for('enclosure' if case == 'enclosure' else 'triangle-'+case.split('-')[1])
    result = []
    for item in source:
        s = copy.deepcopy(effective_spec(item, changed))
        if changed:
            s['amount'] = s['changed_amount']
        s['segments'] = 3 if changed else 2
        s['corner_segments'] = 3 if changed else 2
        s['corner_radius'] = (.075 if s['name']=='connector' else
                              (.035 if changed else .025) if s['name']=='label' else
                              (.1 if changed else .08) if case=='enclosure' else
                              (.4 if changed else .3))
        s['rim_radius'] = ((.02 if changed else .0125) if s['name'] in ('connector','label') else
                           (.05 if changed else .04) if case=='enclosure' else (.15 if changed else .1))
        s['base_radius'] = (0. if s['kind']=='through' else
                            (.015 if changed else .01) if s['name']=='label' else
                            (.035 if changed else .025) if case=='enclosure' else (.1 if changed else .075))
        if case=='enclosure' and s['name']=='connector':
            s['amount'] = .625 if changed else .5
            s['corner_radius']=min(dimensions(s))/2
        result.append(s)
    return result


def profile(s):
    return dict(points=ring(s),corner_radius=s['corner_radius'],corner_segments=s['corner_segments'])


def params(s):
    p = dict(kind=s['kind'],rim_radius=s['rim_radius'],segments=s['segments'])
    if s['kind']!='through':
        p.update(base_radius=s['base_radius'])
        p['height' if s['kind']=='pad' else 'depth']=s['amount']
    return p


def dimensions(s):
    points=ring(s)
    return (sum((a-b)*u for a,b,u in zip(points[1],points[0],s['u'])),
            sum((a-b)*v for a,b,v in zip(points[3],points[0],s['v'])))


def local_loop(s, offset=0.):
    """Explicit fixed-center circular quadrants of an authored rectangle.

    A capsule has two coincident tangent pairs; remove those pairs, retaining
    the same four corner centers and quarter-circle samples.
    """
    w,l=dimensions(s)
    r,n=s['corner_radius'],s['corner_segments']
    assert r>0 and r<=min(w,l)/2 and r+offset>0
    result=[]
    for corner,(x,y,start) in enumerate([(r,r,math.pi),(w-r,r,1.5*math.pi),
                       (w-r,l-r,0.),(r,l-r,.5*math.pi)]):
        for k in range(n+1):
            if k==0 and ((corner in (1,3) and w==2*r) or (corner==2 and l==2*r)):
                continue
            a=start+k*math.pi/(2*n)
            p=[x+(r+offset)*math.cos(a),y+(r+offset)*math.sin(a)]
            result.append(p)
    if l==2*r:
        result.pop()
    return result


def world_loop(s, offset, height):
    n=normal(s)
    return [[s['origin'][i]+x*s['u'][i]+y*s['v'][i]+height*n[i] for i in range(3)]
            for x,y in local_loop(s,offset)]


def quarter_samples(count):
    return [(0.,1.)]+[(math.sin(k*math.pi/(2*count)),math.cos(k*math.pi/(2*count)))
                       for k in range(1,count)]+[(1.,0.)]


def sections(s):
    """Return (offset, normal-height) circular section stations, no planner calls."""
    r,b,d,n=s['rim_radius'],s['base_radius'],s['amount'],s['segments']
    arc=quarter_samples(n)
    if s['kind']=='pad':
        # Concave attachment: floor tangent to vertical footprint wall.
        lower=[(b*(1-a), b*(1-c)) for a,c in arc] if b else [(0.,0.)]
        upper=[(-r*(1-c), d-r+r*a) for a,c in arc] if r else [(0.,d)]
    else:
        lower=[(r*(1-a), -r*(1-c)) for a,c in arc] if r else [(0.,0.)]
        upper=([(-b*(1-c), -d+b-b*a) for a,c in arc]
               if b else [(0.,-d)])
    upper[-1]=(upper[-1][0],d if s['kind']=='pad' else -d)
    return lower+upper


def sampled_area(s, offset):
    """Rectangle minus four corner squares plus four independently summed fans."""
    w,l=dimensions(s)
    r,n=s['corner_radius'],s['corner_segments']
    return (w+2*offset)*(l+2*offset)-(4-2*n*math.sin(math.pi/(2*n)))*(r+offset)**2


def detail_volume(s):
    """Exact integral for the represented straight-sided slabs between samples."""
    rows=sections(s)
    v=sum(abs(z1-z0)*(sampled_area(s,d0)+4*sampled_area(s,(d0+d1)/2)+sampled_area(s,d1))/6
          for (d0,z0),(d1,z1) in zip(rows,rows[1:]))
    return v if s['kind']=='pad' else -v


def rim_sections(changed):
    r=.075 if changed else .0625
    n=3 if changed else 2
    return [(r*(1-c),r*(1-a)) for a,c in quarter_samples(n)]


def rim_volume(changed):
    # Original six-edge L: perimeter49, signed parallel area coefficient4.
    rows=rim_sections(changed)
    def removed(d): return 49*d-4*d*d
    return sum(abs(h1-h0)*(removed(d0)+4*removed((d0+d1)/2)+removed(d1))/6
               for (d0,h0),(d1,h1) in zip(rows,rows[1:]))


def rim_feature(changed=False):
    return dict(name='rim',target=target('solid','rim.ring_0',6),operation=dict(
        operation='rim_fillet',params=dict(radius=.075 if changed else .0625,
                                          segments=3 if changed else 2,boundary='outer')))


def features(case, authored, changed=False):
    source=source_feature('enclosure' if case=='enclosure' else 'triangle-pocket')
    if case=='enclosure':
        source['operation']['params']=parameters('hollow-controls',changed)
    result=[source]+([rim_feature(changed)] if case=='enclosure' else [])
    for s in authored:
        op=dict(operation='rounded_solid_detail',profile=profile(s),params=params(s))
        if s['exit_role']:
            op['exit']=target('solid',s['exit_role'],s['exit_count'])
        result.append(dict(name=s['name'],target=target('solid',s['role'],s['count']),operation=op))
    return result


def commands(case, authored, changed=False, define=False):
    if define:
        return [dict(command='precise_feature_stack',action=dict(action='define',features=features(case,authored,changed)))]
    edits=([dict(action='edit_profile_solid',name='solid',params=parameters('hollow-controls',changed))] if case=='enclosure' else [])
    edits += [dict(action='edit_rounded_solid_detail',name=s['name'],profile=profile(s),params=params(s)) for s in authored]
    if case=='enclosure':
        edits.append(dict(action='edit_rim_fillet',name='rim',params=rim_feature(changed)['operation']['params']))
    return [dict(command='precise_feature_stack',action=dict(action='edit_batch',edits=edits))]


def invalid_edits(case, authored):
    s=authored[0]
    result=[]
    for key,value,code,condition in [
        ('rim_radius',10.,'unsupported_operation','rounded rim and base radii must leave positive straight-wall height'),
        ('segments',1,'invalid_geometry','rounded detail segment counts must be 2..16'),
        ('base_radius',10.,'unsupported_operation','rounded rim and base radii must leave positive straight-wall height')]:
        if key=='base_radius' and s['kind']=='through': continue
        p=params(s);p[key]=value
        result.append((key,dict(action='edit_rounded_solid_detail',name=s['name'],params=p),code,condition))
    p=profile(s);p['corner_radius']=10.
    result.append(('corner_radius',dict(action='edit_rounded_solid_detail',name=s['name'],profile=p,params=params(s)),
                   'invalid_geometry','rounded rectangle radius must be positive'))
    if case=='enclosure':
        result.append(('rim_fit',dict(action='edit_rim_fillet',name='rim',params=dict(radius=1.,segments=3,boundary='outer')),
                       'unsupported_operation','rim wall must be straight normal extrusion with height greater than width'))
    return result


def rejected_actions(case, authored):
    """Each invalid parameter reaches geometry; batch rollback uses distinct names."""
    invalids=invalid_edits(case,authored)
    result=[(name,edit,code,condition) for name,edit,code,condition in invalids]
    if case=='enclosure':
        valid_rim=dict(action='edit_rim_fillet',name='rim',params=rim_feature(False)['operation']['params'])
        valid_detail=dict(action='edit_rounded_solid_detail',name=authored[0]['name'],params=params(specs(case)[0]))
        for valid,invalid in [(valid_rim,invalids[0]),(valid_detail,invalids[-1])]:
            name,edit,code,condition=invalid
            result.append(('batch-'+name,dict(action='edit_batch',edits=[valid,edit]),code,condition))
    return result


def rejection_gate(response, code, condition):
    diagnostic=response['diagnostic']
    while diagnostic.get('cause'):
        diagnostic=diagnostic['cause']
    assert diagnostic['code']==code,response
    assert condition in diagnostic['condition'],response


def geometry_gate(mesh, case, authored, changed=False, export=False):
    report=audit(mesh)
    closed_vertex_fans(mesh)
    assert report['components']==1 and report['boundary_edges']==0,report
    assert report['euler_characteristic']==(0 if case=='enclosure' else 2)-2*sum(s['kind']=='through' for s in authored),report
    expected=base_volume('enclosure' if case=='enclosure' else 'triangle-pocket',changed)+sum(detail_volume(s) for s in authored)
    points=base_points('enclosure' if case=='enclosure' else 'triangle-pocket',changed)
    for s in authored:
        points += [p for d,z in sections(s) for p in world_loop(s,d,z)]
    if case=='enclosure':
        expected -= rim_volume(changed)
        top=4. if changed else 3.5
        for p in rings(.625,top)[0]: points.remove(p)
        for d,h in rim_sections(changed): points += rings(.625-d,top-h)[0]
    worst=compare_points(mesh,points,TOLERANCE)
    error=abs(report['signed_volume']-expected)
    if not export:
        assert error<TOLERANCE,(report,expected,error)
        fields(mesh)
        assert all(f.get('shading','flat')=='flat' for f in mesh['faces'].values())
        assert all(e.get('seam',False) and e.get('crease',0)==0 for e in mesh['edges'].values())
        for owner,f in mesh['faces'].items():
            for chart in (f['corner_uvs'],mesh['game_attributes']['uv1'][owner]):
                assert abs(signed_area(chart))>1e-12
    report.update(expected_signed_volume=expected,absolute_volume_error=error,volume_gate_passed=error<TOLERANCE,
                  maximum_position_error=worst,position_gate_passed=True,exported_volume_is_diagnostic=export)
    return report


def roles_gate(mesh, outputs, authored):
    coverage=set()
    for selection in outputs.values():
        entries=[(e['kind'],str(e['id'])) for e in selection['entities']]
        assert len(entries)==len(set(entries))
        for kind,key in entries:
            assert key in mesh[dict(face='faces',edge='edges',vertex='vertices')[kind]]
            if kind=='face': coverage.add(key)
    assert coverage==set(mesh['faces'])
    for s in authored:
        prefix=s['name']+'.'
        count=len(local_loop(s))
        for role,row in [('opening',sections(s)[0]),('terminal',sections(s)[-1])]:
            members=outputs[prefix+'vertices.'+role]['entities']
            assert len(members)==count and all(e['kind']=='vertex' for e in members)
            compare_points(dict(vertices={str(e['id']):mesh['vertices'][str(e['id'])] for e in members}),world_loop(s,*row),TOLERANCE)
            edges=outputs[prefix+'edges.'+role]['entities']
            assert len(edges)==count and all(e['kind']=='edge' for e in edges)
            ids={str(e['id']) for e in members}
            pairs=[mesh['edges'][str(e['id'])]['vertices'] for e in edges]
            assert all(str(v) in ids for pair in pairs for v in pair)
            assert all(sum(str(v) in [str(a) for a in pair] for pair in pairs)==2 for v in ids)
        for role in ('walls','fillet','rim_fillet','corner_patch'):
            assert outputs[prefix+role]['entities'],(prefix,role)
        assert bool(outputs[prefix+'base_fillet']['entities'])==(s['base_radius']>0)
        cap='top' if s['kind']=='pad' else 'exit_surface' if s['kind']=='through' else 'floor'
        assert outputs[prefix+cap]['entities']
        terminal=world_loop(s,*sections(s)[-1])[0]
        for e in outputs[prefix+cap]['entities']:
            for v in mesh['faces'][str(e['id'])]['vertices']:
                assert abs(sum((a-b)*c for a,b,c in zip(mesh['vertices'][str(v)],terminal,normal(s))))<TOLERANCE
    return output_records(mesh,outputs)


class CompactLog:
    def __init__(self,path): self.file=path.open('w')
    def write(self,line):
        record=json.loads(line)
        record['response_sha256']=hashlib.sha256(encoded(record.pop('response')).encode()).hexdigest()
        self.file.write(encoded(record)+'\n')
    def flush(self): self.file.flush()
    def close(self): self.file.close()


class CompactClient(Client):
    """Retain full requests and response hashes, plus explicit stage artifacts."""
    def __init__(self,*args,**kwargs):
        super().__init__(*args,recording_mode='jsonl',**kwargs)
        self.protocol_log.close()
        self.protocol_log=CompactLog(self.output/'protocol.jsonl')
    def call(self,*args,**kwargs):
        result=super().call(*args,**kwargs)
        record=self.records[-1]
        record['response']=dict(sha256=hashlib.sha256(encoded(record['response']).encode()).hexdigest())
        return result


def snapshot(client, folder):
    path=folder/'scratch.precise.json'
    value=native_snapshot(client,path)
    path.unlink()
    return value


def export_gate(client, folder, revision, mesh, outputs, case, authored, changed):
    path=folder/'detail.glb'
    targets=[target(name.removesuffix('.faces'),'faces',len(selection['entities']))
             for name,selection in outputs.items() if name.endswith('.faces') and selection['entities']]
    client.call(dict(command='precise_export_glb',expected_revision=revision,path=str(path),
        target=dict(source=dict(kind='union',targets=targets),entity_kind='face',min_count=len(mesh['faces']),max_count=len(mesh['faces'])),
        placement=[0,0,0],max_world_error=TOLERANCE))
    triangles=glb_triangles(path)
    report=export_correspondence(triangles,mesh)
    vertices,faces,pairs={},{},set()
    for i,tri in enumerate(triangles):
        ids=[]
        for p in tri:
            matches=[key for key,q in mesh['vertices'].items() if max(abs(a-b) for a,b in zip(p,q))<=TOLERANCE]
            assert len(matches)==1
            key=matches[0]
            if key in vertices: assert vertices[key]==p
            vertices[key]=p;ids.append(key)
        faces[str(i)]=dict(vertices=ids,corner_uvs=[[0,0],[1,0],[0,1]])
        pairs.update(tuple(sorted(pair)) for pair in zip(ids,ids[1:]+ids[:1]))
    decoded=dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))})
    report.update(geometry_gate(decoded,case,authored,changed,export=True))
    return report,sha256(path)


def run_case(binary, folder, reference, case):
    folder.mkdir()
    client=CompactClient(binary,folder,reference,response_timeout=120)
    report=dict(status='running',stages={})
    paired={}
    try:
        caps=client.call(dict(command='capabilities'))
        backend=caps['backend']
        assert (backend=='explicit-reference')==reference
        if not reference: assert caps['adapter']
        report.update(backend=backend,adapter=caps['adapter'])
        client.call(dict(command='precise_begin',expected_revision=0))
        for operation in ('precise_rounded_solid_detail','precise_rim_fillet'):
            save(folder/(operation+'.discovery.json'),client.call(dict(command='describe_operation',operation=operation)))
        authored=specs(case)
        initial=snapshot(client,folder)
        if case=='enclosure':
            domains={}
            for changed in (False,True):
                f=source_feature('enclosure')
                f['operation']['params']=parameters('hollow-controls',changed)
                p=client.call(dict(command='precise_prepare',request_id='source-'+str(changed),expected_revision=0,
                    commands=[dict(command='precise_feature_stack',action=dict(action='define',features=[f]))]))
                original_gate(p['preview']['mesh'],'hollow-controls',**(dict(wall=.625,stations=CHANGED_STATIONS) if changed else {}))
                if not changed: bind_boss_targets(p['preview'],authored)
                domains[str(changed)]=boss_target_domains(p['preview'],authored,changed)
                client.call(dict(command='precise_discard',token=p['token']))
                published_unchanged(initial,snapshot(client,folder))
            save(folder/'frozen-target-domains.json',domains)
        bindings={s['name']:s['role'] for s in authored}
        states={}; roles={}; source=None
        for label,changed,rev in [('baseline',False,1),('changed',True,2),('returned',False,5)]:
            authored=specs(case,changed)
            for s in authored: s['role']=bindings[s['name']]
            out=folder/label; out.mkdir()
            save(out/'authored.json',dict(details=authored,rim=rim_feature(changed) if case=='enclosure' else None))
            request=dict(command='precise_apply',request_id=label,expected_revision=rev-1,
                         commands=commands(case,authored,changed,define=label=='baseline'))
            before=snapshot(client,folder)
            preview=client.call(dict(request,command='precise_prepare'))
            geometry_gate(preview['preview']['mesh'],case,authored,changed)
            published_unchanged(before,snapshot(client,folder))
            if label=='changed':
                committed=client.call(dict(command='precise_commit',token=preview['token']))
                assert mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh'])==mesh_bits(preview['preview']['mesh'])
            else:
                client.call(dict(command='precise_discard',token=preview['token']))
                client.call(dict(command='precise_commit',token=preview['token']),ok=False)
                published_unchanged(before,snapshot(client,folder))
                committed=client.call(request)
            assert committed['current_revision']==rev
            expected_chain=['$base']+[f['name'] for f in features(case,authored,changed)]
            assert [p['program_step'] for p in committed['receipt']['provenance']]==expected_chain
            assert all(p['backend']==backend for p in committed['receipt']['provenance'])
            before=snapshot(client,folder)
            assert client.call(request)['receipt']['replayed']
            published_unchanged(before,snapshot(client,folder))
            state=native_snapshot(client,out/'detail.precise.json')
            assert (out/'detail.precise.json').stat().st_size<=CHECKPOINT_BUDGET
            assert 'precise_rounded_solid_detailing_v1' in state['required_capabilities']
            stack=state['content']['feature_stack']
            assert stack['features']==features(case,authored,changed)
            if source is None: source=stack['source']
            assert stack['source']==source
            mesh=client.call(dict(command='precise_get_mesh'))['mesh']
            assert mesh_bits(mesh)==mesh_bits(state['content']['mesh'])
            inspected=client.call(dict(command='precise_inspect_features',expected_revision=rev))
            assert inspected['executor']=='cpu_inspection' and not inspected['published']
            assert inspected['report']['features']==stack['features']
            roles[label]=roles_gate(mesh,state['content']['outputs'],authored)
            exported,glb_hash=export_gate(client,out,rev,mesh,state['content']['outputs'],case,authored,changed)
            result=dict(geometry=geometry_gate(mesh,case,authored,changed),exported_geometry=exported,
                        checkpoint_bytes=(out/'detail.precise.json').stat().st_size,backend=backend,
                        published_through_prepare_commit=label=='changed')
            save(out/'report.json',result); report['stages'][label]=result
            states[label]=state
            paired[label]=dict(mesh=mesh_bits(mesh),outputs=roles[label],glb_sha256=glb_hash)
            if label=='changed':
                before=snapshot(client,folder)
                report['rejections']=[]
                for name,action,code,condition in rejected_actions(case,authored):
                    for mode in ('precise_apply','precise_prepare'):
                        rejected=client.call(dict(command=mode,request_id=f'invalid-{name}-{mode}',expected_revision=rev,
                            commands=[dict(command='precise_feature_stack',action=action)]),ok=False)
                        rejection_gate(rejected,code,condition)
                        report['rejections'].append(dict(case=name,mode=mode,response=rejected))
                        published_unchanged(before,snapshot(client,folder))
                client.call(dict(command='precise_load',expected_revision=rev,path=str(out/'detail.precise.json')))
                assert encoded(state)==encoded(snapshot(client,folder))
                client.call(dict(command='precise_undo',expected_revision=2))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(states['baseline']['content']['mesh']))
                client.call(dict(command='precise_redo',expected_revision=3))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(mesh))
            if label=='returned':
                client.call(dict(command='precise_load',expected_revision=rev,path=str(out/'detail.precise.json')))
                reopened=folder/'returned-reopened.precise.json'
                assert encoded(state)==encoded(native_snapshot(client,reopened))
                assert reopened.read_bytes()==(out/'detail.precise.json').read_bytes()
                reopened.unlink()
        assert canonical_mesh(states['baseline']['content']['mesh'])==canonical_mesh(states['returned']['content']['mesh'])
        assert roles['baseline']==roles['returned'] and roles['baseline']!=roles['changed']
        paired.update(source=source,requests=request_sequence(client.records,folder))
        report.update(status='passed',preview_privacy_discard_replay=True,successful_prepare_commit=True,rejections_atomic=True,
                      native_reopen_regeneration_undo_redo=True,baseline_return_exact=True,
                      original_source_and_target_domains_frozen=True,checkpoint_budget=CHECKPOINT_BUDGET)
        return report,paired
    except BaseException as error:
        report.update(status='failed',error=str(error) or type(error).__name__)
        raise
    finally:
        try: client.close()
        finally: save(folder/'report.json',report)


def source_overlay(out, sources):
    """Bind reproducible dirty-checkout changes to the retained Git revision."""
    overlay=out/'source-overlay';overlay.mkdir()
    patch=subprocess.check_output(['git','diff','--binary','HEAD','--','crates','scripts','docs',
        'Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT)
    (overlay/'tracked.patch').write_bytes(patch)
    untracked=subprocess.check_output(['git','ls-files','--others','--exclude-standard'],cwd=ROOT,text=True).splitlines()
    copied={}
    for name in untracked:
        if name in sources:
            destination=overlay/'untracked'/name
            destination.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(ROOT/name,destination)
            assert sha256(destination)==sources[name]
            copied[name]=sources[name]
    save(overlay/'manifest.json',dict(git_revision=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
        tracked_patch_sha256=sha256(overlay/'tracked.patch'),untracked_sha256=copied,
        application='apply tracked.patch to the Git revision, then copy untracked/ over the checkout',
        binary_copy_retained=False))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--case',choices=CASES,action='append',dest='cases')
    args=parser.parse_args()
    out=fresh_output(args.out);binary=args.binary.resolve()
    sources=source_hashes();fixtures=frozen_fixtures();binary_hash=sha256(binary)
    source_overlay(out,sources)
    save(out/'metadata.json',dict(binary_sha256=binary_hash,source_sha256=sources,frozen_manifests=fixtures,
        git_revision=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
        git_status=subprocess.check_output(['git','status','--short'],cwd=ROOT,text=True),invocation=sys.argv,
        tolerance=TOLERANCE,optimization='paused',checkpoint_budget=CHECKPOINT_BUDGET))
    reports={};paired={};mode_errors={}
    try:
        modes=['reference','gpu'] if args.mode=='both' else [args.mode]
        for mode in modes:
            reports[mode]={};paired[mode]={};(out/mode).mkdir()

        def run_mode(mode):
            for case in args.cases or CASES:
                reports[mode][case],paired[mode][case]=run_case(binary,out/mode/case,mode=='reference',case)
                print(mode+' '+case+': passed',flush=True)

        errors=[]
        with ThreadPoolExecutor(max_workers=len(modes)) as pool:
            pending={mode:pool.submit(run_mode,mode) for mode in modes}
            for mode,job in pending.items():
                try:
                    job.result()
                except BaseException as error:
                    mode_errors[mode]=str(error) or type(error).__name__
                    errors.append(error)
        if errors: raise errors[0]
        if args.mode=='both': assert paired['reference']==paired['gpu'],'CPU/GPU exact result mismatch'
        assert sha256(binary)==binary_hash,'executable changed during workflow'
        assert source_hashes()==sources,'source files changed during workflow'
        assert frozen_fixtures()==fixtures,'original fixture manifests changed during workflow'
        save(out/'summary.json',dict(status='passed',acceptance_complete=True,
            exact_cpu_gpu_mesh_outputs_source_glb_requests=args.mode=='both',frozen_hashes_verified=True,reports=reports))
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',acceptance_complete=False,error=str(error) or type(error).__name__,mode_errors=mode_errors,completed=reports))
        raise


if __name__=='__main__': main()
