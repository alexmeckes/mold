#!/usr/bin/env python3
"""Freeze selected evidence once, or independently verify retained byte equality.

Run from the repository root. Archive creation refuses existing destination files;
verification reads only and never reruns modeling or recorded evidence drivers.
"""
import argparse,gzip,hashlib,json,pathlib,shutil
ROOT=pathlib.Path.cwd()
DEST=ROOT/'artifacts/full-profile-junctions'
CHUNK=1024*1024

def digest(path, decompressed=False):
    total=0;h=hashlib.sha256()
    with (gzip.open(path,'rb') if decompressed else path.open('rb')) as stream:
        while True:
            block=stream.read(CHUNK)
            if not block:break
            total+=len(block);h.update(block)
    return dict(bytes=total,sha256=h.hexdigest())

def selected():
    mappings=[
        ('artifacts/local/full-profile-final-workflow-2','workflow'),
        ('artifacts/local/full-profile-check-2','checks/workspace-gate'),
        ('artifacts/local/full-profile-root-review-1','checks/root-review'),
        ('artifacts/local/full-profile-full-program-native-probe-1','checks/full-history-native-limit'),
        ('artifacts/local/full-profile-fair-stage-audit-1','checks/fair-stage'),
        ('artifacts/local/boundary-row-example-reference-1','checks/row-example'),
        ('artifacts/local/full-profile-prefair-core-rows-probe-1-quality','checks/order-feasibility'),
        ('artifacts/local/full-profile-self-negative-20261025','checks/self-negative'),
        ('artifacts/local/full-profile-visual-review-2','review'),
    ]
    files=[]
    for source,target in mappings:
        directory=ROOT/source
        assert directory.is_dir(),directory
        files.extend((p,pathlib.Path(target)/p.relative_to(directory)) for p in sorted(directory.rglob('*')) if p.is_file())
    independent=ROOT/'artifacts/local/full-profile-independent-review-1'
    whitelist={'schema-summary.json','check-schema.py','schema-requests.jsonl','schema-responses.jsonl','schema-stderr.log','audit-rows.py','audit-edited-rows.py','audit-shell.py','validate-glbs.cjs','final-summary.json'}
    assert (independent/'final-summary.json').is_file()
    files.extend((p,pathlib.Path('checks/independent')/p.name) for p in sorted(independent.iterdir()) if p.is_file() and (p.name in whitelist or p.name.startswith('final2-')))
    for source,target in [
        ('artifacts/local/full-profile-final-cli-1/manifest.json','checks/final-cli-manifest.json'),
        ('docs/examples/boundary-row-control.jsonl','checks/row-example/example.jsonl'),
        ('scripts/verify_full_profile_junctions.py','workflow/verify-full-profile-junctions.py'),
        ('scripts/full_profile_junction_oracles.py','workflow/full-profile-junction-oracles.py'),
        ('scripts/test_full_profile_junctions.py','workflow/test-full-profile-junctions.py'),
        ('docs/examples/full-profile-junctions.jsonl','workflow/public-program.jsonl'),
        ('docs/examples/full-profile-junction-witnesses.json','workflow/incoming-witnesses.json'),
        ('docs/full-profile-junctions.md','workflow/feature-guide.md'),
        ('artifacts/local/full-profile-selection-probe/full-program-native-probe.py','checks/full-history-native-limit/full-program-native-probe.py'),
        ('artifacts/local/full-profile-selection-probe/complete-program.json','checks/full-history-native-limit/complete-program-input.json'),
    ]:files.append((ROOT/source,pathlib.Path(target)))
    files.append((pathlib.Path(__file__).resolve(),pathlib.Path('retention-driver.py')))
    assert len({str(target) for _,target in files})==len(files)
    assert all(source.is_file() and not source.is_symlink() for source,_ in files)
    return sorted(files,key=lambda row:str(row[1]))

def verify():
    manifest=json.loads((DEST/'manifest.json').read_text())
    for row in manifest['files']:
        target=DEST/row['retained_path']
        assert digest(target)==row['retained'],target
        assert digest(target,row['encoding']=='gzip')==row['original'],target
    for row in manifest.get('referenced_immutable_inputs',[]):assert digest(ROOT/row['path'])==row['original'],row['path']
    return dict(status='passed',files=len(manifest['files']),referenced_immutable_inputs=len(manifest.get('referenced_immutable_inputs',[])),decompressed_equality=True,
        original_bytes=sum(r['original']['bytes'] for r in manifest['files']),
        retained_bytes=sum(r['retained']['bytes'] for r in manifest['files']))

def archive(freeze):
    assert (ROOT/'Cargo.lock').exists(),'run from workspace root'
    assert all(freeze.get(key) for key in ('workflow','independent','root_checks','visual_review','root_review','workflow_sources')),'all owners must explicitly freeze'
    assert not (DEST/'manifest.json').exists(),'archive already exists'
    rows=[]
    sources=selected()
    print(f"Retaining {len(sources)} frozen evidence files",flush=True)
    for source,relative in sources:
        before=source.stat();original=digest(source)
        with source.open('rb') as probe:magic=probe.read(4)
        assert magic not in (b'\x7fELF',b'\xcf\xfa\xed\xfe',b'\xfe\xed\xfa\xcf',b'\xca\xfe\xba\xbe'), 'compiled executable forbidden'
        compressed=source.suffix in ('.json','.jsonl') and original['bytes']>=65536
        target=DEST/pathlib.Path(str(relative)+('.gz' if compressed else ''))
        target.parent.mkdir(parents=True,exist_ok=True)
        assert not target.exists(),target
        if compressed:
            with source.open('rb') as incoming,target.open('xb') as outgoing:
                with gzip.GzipFile(filename='',mode='wb',fileobj=outgoing,compresslevel=9,mtime=0) as stream:shutil.copyfileobj(incoming,stream,CHUNK)
        else:
            with source.open('rb') as incoming,target.open('xb') as outgoing:shutil.copyfileobj(incoming,outgoing,CHUNK)
        after=source.stat()
        assert (before.st_size,before.st_mtime_ns)==(after.st_size,after.st_mtime_ns),'source changed after freeze'
        assert digest(target,compressed)==original,'retained readback differs'
        if original['bytes']>=20*1024*1024:print(f'Retained {relative}',flush=True)
        rows.append(dict(source_path=str(source.relative_to(ROOT)),retained_path=str(target.relative_to(DEST)),encoding='gzip' if compressed else 'raw',original=original,retained=digest(target)))
    references=[]
    for relative in ['artifacts/surface-topology-transitions/workflow/reference/quality_transitioned/model.mesh.json.gz','artifacts/surface-topology-transitions/workflow/reference/quality_transitioned/quality.json','artifacts/surface-topology-transitions/workflow/reference/source/model.mesh.json.gz','artifacts/surface-topology-transitions/workflow/reference/legacy-cage/model.mesh.json.gz','artifacts/surface-topology-transitions/workflow/authored-surface-paths.jsonl','artifacts/surface-topology-transitions/workflow/authored-path-finishing.jsonl']:
        references.append(dict(path=relative,retained_in_existing_repository=True,original=digest(ROOT/relative)))
    manifest=dict(format_version=1,referenced_immutable_inputs=references,evidence_notes={'checks/order-feasibility':'Retained aggregate feasibility measurements and input hashes only. Its exploratory local candidate mesh is not copied; authoritative complete candidates are in workflow/.','checks/self-negative':'Intentional unchanged-candidate rejection; baseline and candidate are the same existing retained finite-subdivision mesh identified in referenced_immutable_inputs.','workflow_source_snapshots':'Final reviewed repository driver/oracle/recipe/witness/guide snapshots; use the repository entrypoint with its helper modules for reproduction.', 'owner_added_reports':'Root verification.md and checks/docs-linkcheck.json may be added after retention and are outside this copied-file manifest.','recorded_scripts':'Recorded source and driver provenance. Never rerun recorded drivers over retained evidence; use a fresh ignored output directory.'},scope='Frozen final full-profile junction evidence; no binaries or failed exploratory runs, except selected full-history native-limit rejection and intentional unchanged-candidate negative control.',compression='gzip level9, mtime0, empty filename for JSON/JSONL >=65536 bytes',freeze_confirmations=freeze,files=rows)
    with (DEST/'manifest.json').open('x') as stream:json.dump(manifest,stream,indent=2);stream.write('\n')
    report=verify()
    with (DEST/'readback.json').open('x') as stream:json.dump(report,stream,indent=2);stream.write('\n')
    print(json.dumps(report,indent=2))

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--freeze-json',type=pathlib.Path);parser.add_argument('--verify',action='store_true');args=parser.parse_args()
    if args.verify:print(json.dumps(verify(),indent=2))
    else:
        assert args.freeze_json,'archive creation needs explicit owner freeze confirmations'
        archive(json.loads(args.freeze_json.read_text()))
