#!/usr/bin/env python3
"""Paired CPU socket/translation/rotation edits with exact native and mesh equality.

Uses one baseline-authored 62-module input, identical policies, alternating warm
samples, and separately reported cold/load costs. Timings include JSONL transport
and decoding; setup, inspection, hashing and checkpoint load are excluded.
"""
import argparse
import copy
import json
import platform
import statistics
from pathlib import Path
from benchmark_incremental_placement import file_hash, hierarchy, paths, save
from benchmark_mesh_processing import ROOT, Session, digest


def fixture(session, checkpoint):
    spec = json.loads((ROOT/'docs/examples/subassemblies/wall.json').read_text())
    lit = lambda value: dict(kind='literal', value=value)
    ref = lambda name: dict(kind='reference', name=name)
    definition = spec['parametric']
    definition['parameters'].update(mount_x=dict(value=4,min=3,max=6),
        seal_x=dict(value=0,min=-1,max=1), plate_angle=dict(value=0,min=-1,max=1))
    frame = spec['instances'][1]['placement']['frame']
    definition['bindings'] += [
        dict(kind='socket_translation',part='wall',socket='right_mount',
             value=[ref('mount_x'),lit(0),lit(0)],tolerance=1e-5),
        dict(kind='instance_rotation',instance='plate',base_frame=copy.deepcopy(frame),
             pivot=[0,0,0],axis=[0,0,1],angle=ref('plate_angle'),tolerance=1e-5),
        dict(kind='instance_translation',instance='seal',
             value=[ref('seal_x'),lit(0),lit(0)],tolerance=1e-5)]
    spec['group_patterns'][0]['pattern'] = dict(kind='grid',counts=[lit(6),lit(10)],
        spacing=[[lit(4),lit(0),lit(0)],[lit(0),lit(3),lit(0)]])
    follower = copy.deepcopy(spec['group_instances'][0])
    follower['name']='follower'
    follower['placement'].update(target_instance='service',target_socket='mount')
    follower['placement']['offset']['translation']=[4,0,0]
    spec['group_instances'].append(follower)
    session.query(dict(command='asset_begin',expected_revision=0))
    commands = [dict(command='define_part',**part) for part in spec['parts']]
    commands += [dict(command='set_instances',instances=spec['instances']),
                 dict(command='set_patterns',patterns=spec['patterns']),
                 dict(command='set_parametric',definition=definition),
                 dict(command='set_groups',groups=spec['groups']),
                 dict(command='set_group_instances',instances=spec['group_instances']),
                 dict(command='set_group_patterns',patterns=spec['group_patterns'])]
    session.query(dict(command='asset_apply',expected_revision=0,
                       request_id='binding-benchmark-source',commands=commands))
    session.query(dict(command='asset_save',path=str(checkpoint)))
    return spec


def check_geometry(before, after, stage):
    assert digest(before['part_sources']) == digest(after['part_sources'])
    old_parts=before['resolved']['assembly']['parts'];new_parts=after['resolved']['assembly']['parts']
    assert old_parts.keys()==new_parts.keys()
    for name in old_parts:
        assert digest(old_parts[name]['mesh'])==digest(new_parts[name]['mesh'])
        assert old_parts[name]['pivot']==new_parts[name]['pivot']
        if stage!='socket' or name!='wall':assert digest(old_parts[name])==digest(new_parts[name])
    assert len(after['resolved']['assembly']['instances'])==621
    assert len(after['resolved']['nodes'])==745
    old,new=paths(before),paths(after);assert old.keys()==new.keys()
    changed=unchanged=0
    for key,node in new.items():
        path=node['path'];root=path[0]
        if digest(node)==digest(old[key]):unchanged+=1;continue
        changed+=1
        if stage=='socket':
            assert root in [dict(kind='named',name=n) for n in ['wall','service','follower']], path
        else:
            assert path[-1]==dict(kind='named',name='seal' if stage=='translation' else 'plate'), path
    if stage=='socket':
        assert changed==25,changed
        assert new_parts['wall']['sockets']['right_mount']['translation']==[4.5,0,0]
        for node in new.values():
            if len(node['path'])==1 and node['path'][0].get('name') in ['service','follower']:
                expected=4.5 if node['path'][0]['name']=='service' else 8.5
                assert node['world_frame']['translation']==[expected,0,0]
    else:assert changed==62,changed
    return dict(changed_nodes=changed,unchanged_nodes=unchanged,
                source_meshes_attributes_and_identities_exact=True,
                unrelated_nodes_exact=True,independent_snap_positions=stage=='socket')


def load(session, checkpoint, revision):
    return session.encoded(json.dumps(dict(command='asset_load', expected_revision=revision,
                                           path=str(checkpoint)))+'\n')[1]


def run_stage(sessions, revisions, checkpoint, out, name, values, repeats):
    commands = [dict(command='set_asset_parameters', values=values)]
    base_revision = json.loads(checkpoint.read_text())['payload']['revision']
    preview = dict(command='asset_preview', expected_revision=base_revision, commands=commands)
    apply = dict(command='asset_apply', expected_revision=base_revision,
                 request_id=f'change-{name}', commands=commands)
    save(out/f'{name}-requests.json', dict(preview=preview, apply=apply))
    row = dict(stage=name, values=values, input_checkpoint_sha256=file_hash(checkpoint),
               load_ms=[], cold_apply_ms=[], cold_preview_ms=[], operations=[])
    cold_apply, cold_preview = [], []
    for index, session in enumerate(sessions):
        row['load_ms'].append(load(session, checkpoint, revisions[index]))
        result, ms = session.encoded(json.dumps(apply)+'\n')
        assert not result['receipt']['parts']
        cold_apply.append(result)
        row['cold_apply_ms'].append(ms)
        load(session, checkpoint, base_revision+1)
        result, ms = session.encoded(json.dumps(preview)+'\n')
        assert result['valid'], result
        cold_preview.append(result)
        row['cold_preview_ms'].append(ms)
        revisions[index] = base_revision
    assert len({digest(value) for value in cold_apply}) == 1
    assert len({digest(value) for value in cold_preview}) == 1
    before = hierarchy(sessions[0], base_revision)
    assert all(digest(hierarchy(session, base_revision)) == digest(before) for session in sessions)
    row['geometry_checks'] = check_geometry(before, cold_preview[0]['changes']['subassemblies'], name)
    save(out/f'{name}-before-hierarchy.json', before)
    save(out/f'{name}-preview.json', cold_preview[0])
    output_checkpoint = out/f'{name}.native.json'
    native_expected = None
    for operation, request in [('preview', preview), ('apply', apply)]:
        samples = [[] for _ in sessions]
        result_hash = digest(cold_preview[0] if operation == 'preview' else cold_apply[0])
        for repeat in range(repeats+1):
            order = list(range(len(sessions)))
            if repeat % 2:
                order.reverse()
            for index in order:
                session = sessions[index]
                if operation == 'apply':
                    load(session, checkpoint, revisions[index])
                    revisions[index] = base_revision
                    hierarchy(session, base_revision)  # Identical untimed preparation query.
                result, ms = session.encoded(json.dumps(request)+'\n')
                if repeat:
                    samples[index].append(ms)
                assert digest(result) == result_hash, (name, operation, 'result mismatch')
                if operation == 'apply':
                    assert not result['receipt']['parts']
                    revisions[index] += 1
                    after = hierarchy(session, revisions[index])
                    check_geometry(before, after, name)
                    session.query(dict(command='asset_save', path=str(output_checkpoint)))
                    blob = output_checkpoint.read_bytes()
                    native_expected = blob if native_expected is None else native_expected
                    assert blob == native_expected, (name, 'native mismatch')
        medians = [statistics.median(sample) for sample in samples]
        measurement = dict(operation=operation, milliseconds=samples, median_ms=medians,
                           speedup=medians[0]/medians[1] if len(medians)==2 else None,
                           request_hash=digest(request), result_hash=result_hash, exact_result_match=True)
        row['operations'].append(measurement)
        print(json.dumps(dict(stage=name, **measurement)), flush=True)
        if operation == 'preview':
            for session in sessions:
                path = out/f'{name}-preview-state.native.json'
                session.query(dict(command='asset_save', path=str(path)))
                assert path.read_bytes() == checkpoint.read_bytes()
            row['preview_checkpoint_exact'] = True
    assert json.loads(native_expected)['payload']['documents'] == json.loads(checkpoint.read_bytes())['payload']['documents']
    row.update(output_checkpoint_sha256=file_hash(output_checkpoint), source_native_documents_exact=True)
    return row, output_checkpoint


def run(binaries,out,repeats):
    checkpoint=out/'initial.native.json'
    with (out/'setup.stderr').open('w') as log:
        source=Session(binaries[0],log)
        try:spec=fixture(source,checkpoint)
        finally:source.close()
    save(out/'fixture.json',spec)
    report=dict(status='running',platform=platform.platform(),modules=62,leaves=621,
                repeats=repeats,warmups=1,scope=__doc__,driver_sha256=file_hash(Path(__file__)),
                fixture_sha256=file_hash(out/'fixture.json'),
                binaries=[dict(path=str(b),sha256=file_hash(b)) for b in binaries],stages=[])
    sessions=[];logs=[];revisions=[]
    try:
        for index,binary in enumerate(binaries):
            log=(out/f'{index}.stderr').open('w');logs.append(log)
            session=Session(binary,log);sessions.append(session)
            session.query(dict(command='asset_begin',expected_revision=0));revisions.append(0)
        original_docs=json.loads(checkpoint.read_text())['payload']['documents']
        for name,values in [('socket',dict(mount_x=4.5)),('translation',dict(seal_x=.125)),
                            ('rotation',dict(plate_angle=.15))]:
            row,checkpoint=run_stage(sessions,revisions,checkpoint,out,name,values,repeats)
            report['stages'].append(row);save(out/'summary.json',report)
        final_hashes=[]
        for index,session in enumerate(sessions):
            before=hierarchy(session,revisions[index])
            moved=copy.deepcopy(spec['group_instances'])
            moved[0]['placement']['offset']['translation']=[0,.5,0]
            result=session.query(dict(command='asset_apply',expected_revision=revisions[index],
                request_id='service-after-bindings',commands=[dict(command='set_group_instances',instances=moved)]))
            assert not result['receipt']['parts'];revisions[index]+=1
            after=hierarchy(session,revisions[index]);old,new=paths(before),paths(after)
            changed=0
            for key,node in new.items():
                if node['path'][0] in [dict(kind='named',name=n) for n in ['service','follower']]:
                    assert digest(node)!=digest(old[key]);changed+=1
                else:assert digest(node)==digest(old[key])
            assert changed==24
            path=out/f'final-{index}.native.json'
            session.query(dict(command='asset_save',path=str(path)));final_hashes.append(file_hash(path))
            assert digest(json.loads(path.read_text())['payload']['documents'])==digest(original_docs)
            session.query(dict(command='asset_undo',expected_revision=revisions[index]));revisions[index]+=1
            assert digest(hierarchy(session,revisions[index])['resolved'])==digest(before['resolved'])
            session.query(dict(command='asset_redo',expected_revision=revisions[index]));revisions[index]+=1
            assert digest(hierarchy(session,revisions[index])['resolved'])==digest(after['resolved'])
            load(session,path,revisions[index]);revisions[index]=5
            assert digest(hierarchy(session,revisions[index]))==digest(after)
        assert len(set(final_hashes))==1
        report.update(status='pass',source_documents_hash=digest(original_docs),
            final_native_sha256=final_hashes[0],subsequent_direct_placement_exact=True,undo_redo_native=True)
    except Exception as error:
        report.update(status='fail',error=repr(error));raise
    finally:
        for session in sessions:session.close()
        for log in logs:log.close()
        save(out/'summary.json',report)
    return report


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline',type=Path,required=True)
    parser.add_argument('--candidate',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--repeats',type=int,default=3)
    args=parser.parse_args();assert 1<=args.repeats<=9
    out=args.out.resolve();assert out.is_relative_to((ROOT/'artifacts/local').resolve())
    out.mkdir(parents=True,exist_ok=False)
    binaries=[args.baseline.resolve()]+([args.candidate.resolve()] if args.candidate else [])
    report=run(binaries,out,args.repeats)
    print(json.dumps(dict(status=report['status'],out=str(out))))


if __name__=='__main__':main()
