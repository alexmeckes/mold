#!/usr/bin/env python3
"""Retain a fresh compact dimensional-junction evidence bundle without binaries."""
import argparse
import gzip
import hashlib
import json
import shutil
import subprocess
from pathlib import Path

from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read


def compressed(path, data):
    path.parent.mkdir(parents=True,exist_ok=True)
    with path.open('wb') as stream:
        with gzip.GzipFile(filename='',fileobj=stream,mode='wb',mtime=0) as zipped:
            zipped.write(data)


def native_bytes(path):
    with (gzip.open(path,'rb') if path.suffix == '.gz' else path.open('rb')) as stream:
        data = stream.read(64*1024*1024+1)
    assert len(data) <= 64*1024*1024, 'unchanged native file bound exceeded'
    return data


def copy_run(source, destination, summaries_only=False):
    destination.mkdir(parents=True)
    delegated = source/'orchestration.json'
    exclude_duplicate_gpu = delegated.exists() and read(delegated).get('status') == 'reference_complete_gpu_delegated'
    for path in sorted(source.rglob('*')):
        if exclude_duplicate_gpu and path.relative_to(source).parts[0] == 'gpu':
            continue
        if not path.is_file() or path.name == 'mesh-cli' or path.suffix in ('.o','.rlib'):
            continue
        if summaries_only and path.name not in ('report.json','summary.json','result.json','superseded.json'):
            continue
        if path.suffix not in ('.json','.jsonl','.gz','.html','.glb','.log'):
            continue
        target = destination/path.relative_to(source)
        target.parent.mkdir(parents=True,exist_ok=True)
        if path.name == 'protocol.json' or path.name.endswith(('.native.json','.mesh.json')):
            compressed(target.with_name(target.name+'.gz'),path.read_bytes())
        else:
            shutil.copyfile(path,target)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture',action='append',required=True,type=Path)
    parser.add_argument('--run',action='append',default=[],help='Unique NAME=PATH for a final run')
    parser.add_argument('--attempt',action='append',default=[],help='Unique NAME=PATH for a superseded attempt summary')
    parser.add_argument('--original-probe',required=True,type=Path)
    parser.add_argument('--prior-quality',required=True,type=Path)
    parser.add_argument('--binary',required=True,type=Path,help='Final immutable binary: hash only, never retained')
    parser.add_argument('--out',required=True,type=Path)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    binary_sha256 = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    fixtures = {}
    catalog = None
    for path in args.fixture:
        fixture = read(path)
        name = fixture.get('variant','baseline')
        assert name not in fixtures
        destination = folder/'fixtures'/name
        destination.mkdir(parents=True)
        save(destination/'authoring-fixture.json',fixture)
        native = native_bytes((path.parent/fixture['source_native']).resolve())
        compressed(destination/'source.native.json.gz',native)
        target_path = path.parent/fixture['frozen_targets']
        target_data = gzip.decompress(target_path.read_bytes()) if target_path.suffix == '.gz' else target_path.read_bytes()
        if catalog is None:
            catalog = target_data
            compressed(folder/'frozen-targets.json.gz',catalog)
        else:
            assert json.loads(catalog) == json.loads(target_data), 'frozen target catalog differs between source variants'
        portable = dict(fixture,source_native='source.native.json.gz',frozen_targets='../../frozen-targets.json.gz')
        save(destination/'fixture.json',portable)
        for filename in ('marked-source.json','acceptance-manifest.json'):
            original = path.parent/filename
            if original.exists():
                compressed(destination/(filename+'.gz'),original.read_bytes())
        fixtures[name] = dict(authoring_fixture_sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                              native_uncompressed_sha256=hashlib.sha256(native).hexdigest())
    runs = {}
    for entry in args.run:
        name,path = entry.split('=',1)
        assert name and '/' not in name and name not in runs
        source = Path(path)
        summary = read(source/'summary.json')
        assert summary['binary_sha256'] == binary_sha256, ('final run used different binary',name)
        copy_run(source,folder/'runs'/name)
        runs[name] = summary
    copy_run(args.original_probe,folder/'original-panel')
    original = read(args.original_probe/'report.json')
    assert original['binary_sha256'] == binary_sha256
    copy_run(args.prior_quality,folder/'prior-strict-quality')
    for entry in args.attempt:
        name,path = entry.split('=',1)
        assert name and '/' not in name
        copy_run(Path(path),folder/'superseded-attempts'/name,True)
    revision = subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()
    readme = """# Dimensional junction evidence

This bundle preserves bounded independent-Y construction/recovery evidence and
the separately mandatory original-panel probe. Read `manifest.json` and each run's
`summary.json`; a successful Y run does not establish full milestone acceptance.
Superseded attempt summaries retain their explicit failures. Optimization is paused.

Replay a portable fixture with an already built compatible CLI into a fresh directory:

```sh
python3 scripts/verify_dimensional_junction_workflow.py \\
  --fixture artifacts/dimensional-junction-modeling/fixtures/baseline/fixture.json \\
  --binary target/release/mesh-cli --mode both --out artifacts/local/my-dimensional-replay
```

The driver decompresses the source into its new output directory and snapshots
the executable before running it. Gzip is evidence transport only; native format,
serialization and the 64 MiB native bound are unchanged. No executable is retained.
Target coordinates/heights are frozen for all eleven meaningful variants.
Generated IDs in source witnesses belong to that exact native revision; program
dependencies use count-checked semantic targets.
"""
    (folder/'README.md').write_text(readme)
    files = {str(p.relative_to(folder)):dict(bytes=p.stat().st_size,sha256=hashlib.sha256(p.read_bytes()).hexdigest())
             for p in sorted(folder.rglob('*')) if p.is_file()}
    save(folder/'manifest.json',dict(status='partial' if original['status'] != 'passed' else 'requires_full_matrix_review',
        binary_sha256=binary_sha256,source_git_revision=revision,
        source_tree_state='working tree including dimensional junction modeling changes; final commit recorded separately',
        original_panel_status=original['status'],fixtures=fixtures,runs=runs,files=files,
        executable_retained=False,native_format_or_bound_changed=False))
    print(f'Retained {len(files)+1} files; binary SHA {binary_sha256}; original-panel status {original["status"]}')


if __name__ == '__main__':
    main()
