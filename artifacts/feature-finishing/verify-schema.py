#!/usr/bin/env python3
"""Audit discoverable schemas, fixture syntax and local documentation links.

Requires Python jsonschema; geometry execution is verified by verify.py.
"""
import argparse
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import subprocess

import jsonschema

ROOT = Path(__file__).resolve().parents[2]
FIX = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--requests', type=Path, help='Workflow attempt directory')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    report = {'status': 'running', 'binary_sha256': digest(args.binary),
              'driver_sha256': digest(Path(__file__))}
    try:
        def requests(values):
            run = subprocess.run([str(args.binary.resolve()), 'run', '--reference'],
                input=''.join(json.dumps(v)+'\n' for v in values), text=True,
                capture_output=True, check=True, timeout=120, cwd=ROOT)
            rows = [json.loads(line) for line in run.stdout.splitlines()]
            assert len(rows) == len(values) and all(row['ok'] for row in rows), rows
            return [row['result'] for row in rows]

        cap, bundle = requests([{'command': 'capabilities'}, {'command': 'schema'}])
        assert 'feature_finishing_v1' in cap['document_capabilities']
        schemas = bundle['schemas']
        for schema in schemas.values():
            jsonschema.Draft202012Validator.check_schema(schema)
        validators = {k: jsonschema.Draft202012Validator(s) for k,s in schemas.items()}
        names = {v['properties']['kind']['const'] for v in schemas['operation']['oneOf']}
        assert names == set(bundle['contracts']) == set(cap['operations'])
        assert {'pocket_finish','raised_profile','path_feature'} <= names
        for name, contract in bundle['contracts'].items():
            validators['operation'].validate(contract['example'])
            assert contract['example']['kind'] == name
        focused = requests([{'command':'describe_operation','operation':name} for name in sorted(names)])
        runner = module('check_runner', ROOT/'scripts/check.py')
        focused_count = 0
        for item in focused:
            contract = bundle['contracts'][item['operation']]
            assert item['contract'] == contract
            for schema in item['schemas'].values():
                if schema is not None:
                    runner.check_schema_refs(schema)
                    jsonschema.Draft202012Validator.check_schema(schema)
                    focused_count += 1
            jsonschema.Draft202012Validator(item['schemas']['operation']).validate(contract['example'])
        inputs = {}
        for name, schema in [('enclosure-program.json','program'),('assembly.json','assembly'),('export-options.json','glb_options')]:
            path = FIX/name
            validators[schema].validate(json.loads(path.read_text()))
            inputs[str(path.relative_to(ROOT))] = digest(path)
        count = 0
        if args.requests:
            paths = {p.with_suffix('') if p.suffix == '.gz' else p
                     for pattern in ['protocol.json', 'protocol.json.gz']
                     for p in args.requests.rglob(pattern)}
            for raw in sorted(paths):
                archive = raw.with_suffix('.json.gz')
                path = archive if archive.exists() else raw
                data = gzip.decompress(path.read_bytes()) if path.suffix == '.gz' else path.read_bytes()
                for record in json.loads(data):
                    validators['request'].validate(record['request'])
                    count += 1
                inputs[str(path.resolve().relative_to(ROOT))] = digest(path)
        examples = 0
        for doc in ['docs/pocket-finishing.md','docs/raised-profiles.md','docs/path-features.md']:
            for block in re.findall(r'```json\n(.*?)\n```', (ROOT/doc).read_text(), re.S):
                value = json.loads(block)
                if 'version' in value and 'steps' in value:
                    validators['program'].validate(value)
                    requests([{'command':'apply','request_id':'documented-example','expected_revision':0,'commands':[{'command':'define_program','program':value}]}])
                else:
                    validators['operation' if 'kind' in value else 'request'].validate(value)
                examples += 1
        # Complete fenced-shell JSONL and linked file examples are executable too.
        line_examples = [json.loads(line) for line in (ROOT/'docs/examples/pocket-finishing.jsonl').read_text().splitlines() if line.strip()]
        for request in line_examples:
            validators['request'].validate(request)
        requests(line_examples)
        examples += len(line_examples)
        path_doc = (ROOT/'docs/path-features.md').read_text()
        match = re.search(r"<<'JSONL'\n(.*?)\nJSONL", path_doc, re.S)
        assert match
        line_examples = [json.loads(line) for line in match.group(1).splitlines()]
        for request in line_examples:
            validators['request'].validate(request)
        requests(line_examples)
        examples += len(line_examples)
        docs = [ROOT/p for p in ['README.md','AGENTS.md','docs/README.md',
                'docs/implementation-plan.md','docs/pocket-finishing.md','docs/raised-profiles.md','docs/path-features.md','docs/verification-history.md']]
        docs += sorted(FIX.glob('*.md'))
        links = module('doc_audit', ROOT/'artifacts/shell-finishing/verify-schema.py').doc_links(docs)
        report.update(status='pass', schema_count=len(schemas), operation_contract_count=len(names),
            focused_schema_count=focused_count, request_count=count, documented_examples=examples,
            local_link_count=len(links), inputs=inputs,
            documents={str(p.relative_to(ROOT)):digest(p) for p in docs})
    except Exception as error:
        report.update(status='fail', error=str(error))
        raise
    finally:
        (args.out/'report.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
