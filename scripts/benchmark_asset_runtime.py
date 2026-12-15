#!/usr/bin/env python3
"""Paired CPU JSONL latency with identical native inputs and complete output hashes.

Startup, fixture creation, request encoding and result hashing are untimed.
Transport, execution and response parsing are timed. Save/export include file I/O.
All source/geometry/validation controls are identical across executable pairs.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
from benchmark_mesh_processing import Session, digest, ROOT

CASES = ['hatch_3', 'hatch_31', 'hatch_61', 'materials_1', 'materials_8', 'materials_32']


def setup(session, case, checkpoint):
    if case.startswith('hatch_'):
        spec=json.loads((ROOT/'docs/examples/subassemblies/wall.json').read_text())
        count=int(case.split('_')[1]);shapes={3:(1,2),31:(5,6),61:(6,10)};rows,cols=shapes[count]
        literal=lambda x:dict(kind='literal',value=x)
        spec['group_patterns'][0]['pattern']=dict(kind='grid',counts=[literal(rows),literal(cols)],
            spacing=[[literal(4),literal(0),literal(0)],[literal(0),literal(3),literal(0)]])
        session.query(dict(command='asset_begin',expected_revision=0))
        commands=[dict(command='define_part',**p) for p in spec['parts']]+[
            dict(command='set_instances',instances=spec['instances']),dict(command='set_patterns',patterns=spec['patterns']),
            dict(command='set_parametric',definition=spec['parametric']),dict(command='set_groups',groups=spec['groups']),
            dict(command='set_group_instances',instances=spec['group_instances']),dict(command='set_group_patterns',patterns=spec['group_patterns'])]
        session.query(dict(command='asset_apply',expected_revision=0,request_id='benchmark-source',commands=commands))
        session.query(dict(command='asset_save',path=str(checkpoint)))
        controls=[dict(command='set_asset_parameters',values=spec['edited_parameters']),dict(command='set_group_instances',instances=spec['edited_group_instances'])]
        return dict(kind='asset',revision=1,modules=count,baseline_leaves=count*10+1,preview_leaves=count*14+1,
                    controls=controls,materials=spec['materials'],fixture_hash=digest(spec))
    count=int(case.split('_')[1])
    session.query(dict(command='apply',expected_revision=0,request_id='grid',commands=[dict(command='operation',operation={
        'kind':'game','parameters':{'kind':'create','surface':{'kind':'grid','size':[8,8],'divisions':[8,8]},'origin':[0,0,0],'material':0}},output_prefix='source')]))
    mesh=session.query(dict(command='get_mesh'))['mesh'];faces=sorted(map(int,mesh['faces']))
    assert len(faces)==64
    commands=[dict(command='operation',operation=dict(kind='set_material',parameters=dict(faces=faces[i::count],material=i))) for i in range(count)]
    session.query(dict(command='apply',expected_revision=1,request_id='materials',commands=commands))
    session.query(dict(command='save',path=str(checkpoint)))
    mesh=session.query(dict(command='get_mesh'))['mesh']
    return dict(kind='ordinary',revision=2,materials=count,faces=64,source_hash=digest(mesh))


def requests(meta,out,case):
    if meta['kind']=='asset':
        return [('inspect',dict(command='asset_inspect')),
                ('hierarchy',dict(command='asset_inspect_subassemblies',expected_revision=1)),
                ('assemble',dict(command='asset_assemble')),
                ('preview',dict(command='asset_preview',expected_revision=1,commands=meta['controls'])),
                ('export',dict(command='asset_export_glb',path=str(out/f'{case}.glb'),options=dict(materials=meta['materials']))),
                ('save',dict(command='asset_save',path=str(out/f'{case}-resaved.native.json')))]
    return [('export',dict(command='export_glb',path=str(out/f'{case}.glb'),options={}))]


def validate_result(name,result,meta):
    if name=='preview':
        assert result['valid'],result
        assert len(result['changes']['subassemblies']['resolved']['assembly']['instances'])==meta['preview_leaves']
    if name=='assemble':assert len(result['assembly']['instances'])==meta['baseline_leaves']


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--baseline',type=Path,required=True)
    p.add_argument('--candidate',type=Path);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--repeats',type=int,default=5);p.add_argument('--case',action='append',choices=CASES,dest='cases')
    p.add_argument('--profile',choices=['preview','export'],help='Single-binary stack profile; timings are exploratory, not comparison evidence')
    a=p.parse_args();assert 1<=a.repeats<=9
    out=a.out.resolve();assert out.is_relative_to((ROOT/'artifacts/local').resolve());out.mkdir(parents=True,exist_ok=False)
    binaries=[a.baseline.resolve()]+([a.candidate.resolve()] if a.candidate else [])
    report=dict(status='running',scope='Persistent CPU reference JSONL; encode/setup/hash excluded; transport/execution/decode included; export/save include I/O',
                platform=platform.platform(),machine=platform.machine(),warmups=1,repeats=a.repeats,
                driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                binaries=[dict(path=str(b),sha256=hashlib.sha256(b.read_bytes()).hexdigest()) for b in binaries],
                order='alternating baseline/candidate per repetition',profiled=bool(a.profile),cases=[])
    try:
        for case in a.cases or CASES:
            checkpoint=out/f'{case}.native.json'
            with (out/f'{case}-setup.stderr').open('w') as log:
                s=Session(binaries[0],log)
                try:meta=setup(s,case,checkpoint)
                finally:s.close()
            sessions=[];logs=[]
            row=dict(case=case,fixture=meta,checkpoint_sha256=hashlib.sha256(checkpoint.read_bytes()).hexdigest(),operations=[])
            try:
                for i,binary in enumerate(binaries):
                    log=(out/f'{case}-{i}.stderr').open('w');logs.append(log);s=Session(binary,log);sessions.append(s)
                    if meta['kind']=='asset':s.query(dict(command='asset_begin',expected_revision=0))
                    s.query(dict(command='asset_load' if meta['kind']=='asset' else 'load',expected_revision=0,path=str(checkpoint)))
                for name,request in requests(meta,out,case):
                    encoded=json.dumps(request)+'\n';hashes=[];file_hashes=[];times=[[] for _ in sessions]
                    for s in sessions:
                        result,_=s.encoded(encoded);validate_result(name,result,meta);hashes.append(digest(result))
                        file_hashes.append(hashlib.sha256(Path(request['path']).read_bytes()).hexdigest() if name in ('export','save') else None)
                    assert len(set(hashes))==1 and len(set(file_hashes))==1,(case,name,'warmup output mismatch')
                    if a.profile and name==a.profile:
                        assert len(sessions)==1
                        profiler=subprocess.Popen(['sample',str(sessions[0].process.pid),'3','1','-file',str(out/f'{case}-{name}.sample.txt')],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
                        while profiler.poll() is None:sessions[0].encoded(encoded)
                    for repeat in range(a.repeats):
                        order=range(len(sessions)) if repeat%2==0 else reversed(range(len(sessions)))
                        for i in order:
                            result,ms=sessions[i].encoded(encoded);times[i].append(ms);validate_result(name,result,meta)
                            assert digest(result)==hashes[0],(case,name,'semantic mismatch')
                            if name in ('export','save'):assert hashlib.sha256(Path(request['path']).read_bytes()).hexdigest()==file_hashes[0],(case,name,'file mismatch')
                    medians=[statistics.median(t) for t in times]
                    row['operations'].append(dict(operation=name,request_hash=digest(request),exact_result_match=True,result_hash=hashes[0],
                        file_hash=file_hashes[0],milliseconds=times,median_ms=medians,speedup=medians[0]/medians[1] if len(medians)==2 else None))
                    print(json.dumps(dict(case=case,**row['operations'][-1])),flush=True)
                # Read-only operations and private previews must leave native state exact.
                if meta['kind']=='asset':
                    for s in sessions:
                        path=out/f'{case}-post.native.json';s.query(dict(command='asset_save',path=str(path)))
                        assert path.read_bytes()==checkpoint.read_bytes(),case
                    row['source_checkpoint_unchanged']=True
            finally:
                for s in sessions:s.close()
                for log in logs:log.close()
            report['cases'].append(row);(out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
        report['status']='pass'
    finally:
        (out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(dict(status=report['status'],out=str(out))))


if __name__=='__main__':main()
