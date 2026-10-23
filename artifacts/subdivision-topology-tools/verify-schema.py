#!/usr/bin/env python3
"""Check all current schemas/contracts, runnable request syntax and local doc links.
Requires jsonschema. Output must be a fresh directory.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import jsonschema

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'scripts'))
from check import check_schema_refs, save


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    result = subprocess.run([str(args.binary.resolve()), 'run', '--reference'],
        input='{"command":"schema"}\n', text=True, capture_output=True, check=True, timeout=120)
    response = json.loads(result.stdout)
    assert response['ok'], response
    bundle = response['result']
    validators = {}
    for name, schema in bundle['schemas'].items():
        check_schema_refs(schema)
        jsonschema.Draft202012Validator.check_schema(schema)
        validators[name] = jsonschema.Draft202012Validator(schema)
    assert bundle['contracts'] == json.loads((ROOT/'crates/mesh-document/src/operation-contracts.json').read_text())
    kinds = {v['properties']['kind']['const'] for v in bundle['schemas']['operation']['oneOf']}
    assert kinds == set(bundle['contracts'])
    for name, contract in bundle['contracts'].items():
        validators['operation'].validate(contract['example'])
        assert contract['example']['kind'] == name
    program = next(json.loads(line)['commands'][0]['program'] for line in (ROOT/'docs/examples/subdivision-topology.jsonl').read_text().splitlines() if json.loads(line).get('command') == 'apply')
    validators['program'].validate(program)
    requests = 0
    for file in sorted((ROOT/'docs/examples').glob('*.jsonl')):
        for line in file.read_text().splitlines():
            if line.strip():
                validators['request'].validate(json.loads(line))
                requests += 1
    spec = importlib.util.spec_from_file_location('link_audit', ROOT/'artifacts/shell-finishing/verify-schema.py')
    helper = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(helper)
    docs = [ROOT/'README.md', ROOT/'CONTRIBUTING.md', ROOT/'AGENTS.md']
    docs += sorted((ROOT/'crates').glob('*/README.md'))
    docs += sorted((ROOT/'docs').glob('*.md')) + sorted(FIXTURE.glob('*.md'))
    links = helper.doc_links(docs)
    report = dict(status='pass', scope='schemas, contract examples, request syntax and local Markdown links',
        binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        schema_count=len(validators), operation_contract_count=len(kinds),
        validated_request_count=requests, documentation_files=len(docs), local_link_count=len(links))
    save(args.out/'report.json', report)
    save(args.out/'local-links.json', links)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
