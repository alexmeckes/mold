#!/usr/bin/env python3
"""Execute all three milestone examples on reference and actual GPU; run at repo root."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
sys.dont_write_bytecode = True
ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / 'scripts'))
from check import Client, save
p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--out', type=Path, required=True)
a = p.parse_args()
a.out.mkdir(parents=True, exist_ok=False)
binary = a.binary.resolve()
digest = hashlib.sha256(binary.read_bytes()).hexdigest()
results, checks = {}, {}
for name in ('extrude-normal-region', 'inset-curved-region', 'fit-patch-boundary'):
    source = ROOT / 'docs/examples' / (name + '.jsonl')
    requests = [json.loads(line) for line in source.read_text().splitlines() if line.strip()]
    results[name] = {}
    checks[name] = dict(requests_per_executor=len(requests), source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(), executors={})
    for mode in ('reference', 'gpu'):
        out = a.out / (name + '-' + mode)
        out.mkdir()
        client = Client(binary, out, mode == 'reference', response_timeout=180)
        try:
            caps = client.call(dict(command='capabilities'))
            if mode == 'reference':
                assert caps['backend'] == 'explicit-reference'
            else:
                assert caps['backend'] != 'explicit-reference' and caps.get('adapter')
            for request in requests:
                client.call(request)
            mesh = client.call(dict(command='get_mesh'))['mesh']
            results[name][mode] = mesh
            checks[name]['executors'][mode] = dict(backend=caps['backend'], adapter=caps.get('adapter'), final_faces=len(mesh['faces']))
        finally:
            client.close()
    assert results[name]['reference'] == results[name]['gpu'], name
    checks[name]['exact_final_mesh'] = True
assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
save(a.out / 'report.json', dict(status='pass', binary_sha256=digest, examples=checks,
    driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()))
print(json.dumps(checks, indent=2))
