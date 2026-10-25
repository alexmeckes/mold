"""Independently verify lossless retention and all complete CPU/Metal pairs."""
import gzip
import hashlib
import json
from pathlib import Path
import sys

root, output = map(Path, sys.argv[1:])
assert not output.exists(), 'Use a fresh report path'
sha = lambda data: hashlib.sha256(data).hexdigest()

def read(relative):
    path = root / relative
    return path.read_bytes() if path.exists() else gzip.decompress(Path(str(path)+'.gz').read_bytes())

def data(relative):
    return json.loads(read(relative))

manifest = data('files.json')
for row in manifest['files']:
    encoded = (root / row['retained_path']).read_bytes()
    assert len(encoded) == row['retained_bytes'] and sha(encoded) == row['retained_sha256']
    raw = gzip.decompress(encoded) if row['lossless_gzip'] else encoded
    assert len(raw) == row['original_bytes'] and sha(raw) == row['original_sha256']
summary, comparison = data('summary.json'), data('comparison.json')
assert summary['status'] == comparison['status'] == 'passed'
assert summary['exact_complete_mesh_and_glb_agreement']
assert comparison['gpu_executor']['adapter']['backend'] == 'Metal'
assert len(comparison['pairs']) == 20
pairs = {}
for key, expected in comparison['pairs'].items():
    if key in ('base','border','cage','shell','smooth'):
        stem = f'{key}/model'
    elif key == 'changed_cage':
        stem = 'cage/changed-authoring'
    elif key.startswith('derived_'):
        stem = f'cage/{key.removeprefix("derived_")}-derived'
    elif key.startswith('control_'):
        stem = f'controls/{key.removeprefix("control_")}/model'
    elif key == 'legacy_cage':
        stem = 'legacy-cage/model'
    else:
        assert key.startswith('quality_'), key
        stem = f'{key}/finite-subdivision'
    a, b = [data(f'{mode}/{stem}.mesh.json') for mode in ('reference','gpu')]
    assert a == b, key
    canonical = json.dumps(a,sort_keys=True,separators=(',',':')).encode()
    assert sha(canonical) == expected['complete_mesh_canonical_json_sha256'], key
    ga, gb = [read(f'{mode}/{stem}.glb') for mode in ('reference','gpu')]
    assert ga == gb and sha(ga) == expected['glb_sha256'], key
    pairs[key] = {'complete_mesh_exact':True,'glb_bytes_exact':True,'mesh_sha256':sha(canonical),'glb_sha256':sha(ga)}
for mode in ('reference','gpu'):
    before = data(f'{mode}/quality_before/report.json')
    for label in ('after','changed'):
        after = data(f'{mode}/quality_{label}/report.json')
        for family in ('regions','independent_authored_targets'):
            assert [r['region'] for r in before[family]] == [r['region'] for r in after[family]]
            assert all(r['metrics']['samples'] == 289 for r in after[family])
        assert before['independent_target_definitions'] == after['independent_target_definitions']
for label in ('before','after','changed'):
    reference = data(f'reference/quality_{label}/report.json')
    gpu = data(f'gpu/quality_{label}/report.json')
    for key in ('regions','independent_authored_targets','independent_target_definitions'):
        assert reference[key] == gpu[key], (label,key)
report = {'status':'passed','executor':'root independent Python retained-byte and complete-payload review',
          'retained_files_verified':len(manifest['files']), 'complete_mesh_pairs':20,'exact_glb_pairs':20,
          'fixed_regions_and_independent_targets_unchanged':True,
          'all_cpu_metal_quality_metrics_exact':True,'pairs':pairs,
          'adapter':comparison['gpu_executor']['adapter']}
output.write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({k:v for k,v in report.items() if k!='pairs'},indent=2))
