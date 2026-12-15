#!/usr/bin/env python3
"""Reproduce the seven final engine comparisons with explicit frozen CLI paths."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile

HERE=Path(__file__).resolve().parent

def root():
    for p in HERE.parents:
        if (p/'Cargo.toml').is_file() and (p/'scripts/benchmark_live_shape_edit.py').is_file():return p
    raise RuntimeError('place this reproduction folder inside the geometry checkout')

def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()

def verified_inputs(repo):
    manifest=json.loads((HERE/'manifest.json').read_text())
    for prefix,entries in [(repo,manifest['repo_files_sha256']),(HERE,manifest['package_files_sha256'])]:
        for name,expected in entries.items():
            actual=sha(prefix/name)
            if actual!=expected:raise RuntimeError(f'frozen source changed: {name}: {actual} != {expected}')
    spec=manifest['hatch_archive']
    with tarfile.open(repo/spec['path'],'r:gz') as archive:
        member=archive.getmember(spec['member'])
        if not member.isfile():raise RuntimeError('hatch archived member must be a regular file')
        with archive.extractfile(member) as stream:data=stream.read()
    if hashlib.sha256(data).hexdigest()!=spec['member_sha256']:raise RuntimeError('hatch archived member SHA mismatch')
    return manifest,data

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('baseline',type=Path,nargs='?')
    parser.add_argument('candidate',type=Path,nargs='?')
    parser.add_argument('out',type=Path,nargs='?')
    parser.add_argument('--verify-only',action='store_true',help='Verify source/archive hashes only; no binaries or timings.')
    args=parser.parse_args();repo=root();manifest,hatch=verified_inputs(repo)
    if args.verify_only:
        print('Verified packaged/repository sources and exact archived hatch member; no binary execution.');return 0
    if any(x is None for x in [args.baseline,args.candidate,args.out]):parser.error('baseline candidate and fresh out are required')
    baseline=args.baseline.resolve(strict=True);candidate=args.candidate.resolve(strict=True)
    if baseline==candidate:parser.error('two distinct frozen CLI paths are required')
    out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    inputs=out/'inputs';inputs.mkdir();fixture=inputs/'hatch.native.json';fixture.write_bytes(hatch)
    b=repo/'benchmarks/overnight-modeling-2026-12-05'
    common=['--baseline',str(baseline),'--candidate',str(candidate)]
    commands=[
      ('plate',[str(HERE/'cumulative_plate.py'),*common,'--pairs','8','--out',str(out/'plate')]),
      ('four-assets',[str(b/'quad-fold/quad_assay.py'),*common,'--repeats','7','--include-native-load','--out',str(out/'four-assets')]),
      ('precise-native',[str(HERE/'precise_native_pairs.py'),*common,'--only-archives','--archive',str(repo/'artifacts/precise-surface-solids/checks/legacy/old.precise.json.gz'),'--archive',str(repo/'artifacts/precise-feature-stack/canopy/reference/returned/canopy.precise.json.gz'),'--pairs','7','--out',str(out/'precise-native')]),
      ('precise-shell',[str(b/'precise-authoring/shell_edits.py'),*common,'--pairs','7','--edits','12','--out',str(out/'precise-shell')]),
      ('hatch-history',[str(HERE/'hatch_fork_cumulative.py'),*common,'--fixture',str(fixture),'--pairs','7','--edits','16','--out',str(out/'hatch-history')]),
      ('spatial-reads',[str(b/'published-spatial-queries/spatial_read_pairs.py'),*common,'--pairs','7','--out',str(out/'spatial-reads')]),
      ('six-port-sweep',[str(HERE/'perforated_flange_pairs.py'),'--sweep',*common,'--pairs','7','--out',str(out/'six-port-sweep')]),
    ]
    summary=dict(baseline=dict(path=str(baseline),sha256=sha(baseline)),candidate=dict(path=str(candidate),sha256=sha(candidate)),hatch=manifest['hatch_archive'],complete=False,ok=False,suites=[])
    (out/'commands.json').write_text(json.dumps(commands,indent=2)+'\n')
    for name,command in commands:
        with (out/(name+'.log')).open('w') as log:
            result=subprocess.run([sys.executable,*command],cwd=repo,stdout=log,stderr=subprocess.STDOUT,check=False)
        row=dict(name=name,returncode=result.returncode,ok=result.returncode==0,summary=f'{name}/summary.json',log=name+'.log')
        summary['suites'].append(row)
        with (out/'status.txt').open('a') as status:status.write(f"{name} {'passed' if row['ok'] else 'failed'}\n")
        summary['complete']=len(summary['suites'])==len(commands);summary['ok']=summary['complete'] and all(s['ok'] for s in summary['suites'])
        (out/'reproduction.json').write_text(json.dumps(summary,indent=2)+'\n')
    links=['# Reproduction outputs','',*[f"- [{name}]({name}/summary.json) · [log]({name}.log)" for name,_ in commands]]
    (out/'README.md').write_text('\n'.join(links)+'\n')
    return 0 if summary['ok'] else 1

if __name__=='__main__':raise SystemExit(main())
