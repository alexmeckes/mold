"""Replay a retained old precise checkpoint; compare coordinates and typed fields."""
import copy, gzip, json, struct, sys
from pathlib import Path
sys.path.insert(0, 'scripts')
from check import Client, ROOT, save
from verify_environment_courtyard import close_client, sha, compress_exact

def f32_fields(value):
    if isinstance(value, float):
        return struct.pack('<f', value).hex()
    if isinstance(value, list):
        return [f32_fields(x) for x in value]
    if isinstance(value, dict):
        return {k: f32_fields(x) for k, x in value.items()}
    return value

def canonical(mesh):
    result = copy.deepcopy(mesh)
    result['vertices'] = {k: [struct.pack('<d', x).hex() for x in p] for k, p in mesh['vertices'].items()}
    for field in ('faces', 'edges', 'game_attributes'):
        if field in result:
            result[field] = f32_fields(result[field])
    return result

out = ROOT / sys.argv[1]
out.mkdir()
old = ROOT / 'artifacts/precise-modeling-boundary/original-paired-3/reference/precise.native.json.gz'
source = out / 'old.precise.json'
source.write_bytes(gzip.decompress(old.read_bytes()))
original = json.loads(source.read_text())
client = Client(ROOT / 'target/release/mesh-cli', out, True, recording_mode='jsonl', response_timeout=120)
report = dict(status='running', source=str(old.relative_to(ROOT)), source_sha256=sha(old), binary_sha256=sha(ROOT / 'target/release/mesh-cli'))
try:
    result = client.call(dict(command='precise_load', expected_revision=0, path=str(source)))
    mesh = client.call(dict(command='precise_get_mesh'))['mesh']
    assert canonical(mesh) == canonical(original['payload']['content']['mesh'])
    saved = out / 'resaved.precise.json'
    client.call(dict(command='precise_save', path=str(saved)))
    assert json.loads(saved.read_text()) == original
    report.update(status='passed', exact_f64_position_bits=True, exact_f32_attribute_bits=True,
                  exact_topology_ids=True, exact_native_envelope=True, backend='explicit-reference', revision=result['revision'])
    print('Retained precise checkpoint: exact typed mesh and native envelope.')
except BaseException as error:
    report.update(status='failed', error=str(error))
    raise
finally:
    save(out / 'report.json', report)
    close_client(client, out)
    for path in [source, out / 'resaved.precise.json']:
        if path.exists(): compress_exact(path)
