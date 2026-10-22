#!/usr/bin/env python3
"""Audit catalogue schemas, fixed contracts, runnable examples and Markdown links.

Requires jsonschema (for example /tmp/geometry-schema-venv/bin/python).
Choose a NEW --out directory: no recorded evidence is overwritten. Geometry and
GPU execution of the power-unit fixture are checked separately by verify.py.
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
NEW_OPERATIONS = {'closed_path_feature', 'edge_flange', 'feature_pattern'}
GUIDES = ['closed-path-features', 'edge-flanges', 'feature-patterns', 'live-component-selections']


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
    parser.add_argument('--requests', type=Path, help='Workflow attempt directory with protocol.json[.gz] logs')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    report = {'status': 'running', 'binary_sha256': digest(args.binary),
              'driver_sha256': digest(Path(__file__)),
              'scope': 'catalogue/schema completeness, contract examples, reference example execution and local Markdown links; power-unit geometry/GPU execution verified separately'}
    inputs = {}
    try:
        execution_logs = []

        def requests(values, label):
            run = subprocess.run([str(args.binary.resolve()), 'run', '--reference'],
                input=''.join(json.dumps(v)+'\n' for v in values), text=True,
                capture_output=True, check=True, timeout=120, cwd=ROOT)
            rows = [json.loads(line) for line in run.stdout.splitlines()]
            assert len(rows) == len(values) and all(row['ok'] for row in rows), (label, rows)
            execution_logs.append({'label': label, 'requests': values, 'responses': rows, 'stderr': run.stderr})
            return [row['result'] for row in rows]

        cap, bundle = requests([{'command': 'capabilities'}, {'command': 'schema'}], 'discovery')
        assert 'closed_features_v1' in cap['document_capabilities']
        schemas = bundle['schemas']
        assert {'component_selection', 'request', 'command', 'operation', 'selection_operation', 'program'} <= schemas.keys()
        runner = module('check_runner', ROOT/'scripts/check.py')
        for schema in schemas.values():
            runner.check_schema_refs(schema)
            jsonschema.Draft202012Validator.check_schema(schema)
        validators = {k: jsonschema.Draft202012Validator(s) for k,s in schemas.items()}
        fixed_contracts = json.loads((ROOT/'crates/mesh-document/src/operation-contracts.json').read_text())
        assert bundle['contracts'] == fixed_contracts, 'Compiled catalogue differs from checked-in fixed contracts'
        names = {v['properties']['kind']['const'] for v in schemas['operation']['oneOf']}
        assert names == set(bundle['contracts']) == set(cap['operations'])
        assert NEW_OPERATIONS <= names
        for name, contract in bundle['contracts'].items():
            assert contract['selection'] and contract['constraints'] and isinstance(contract['face_roles'], list), name
            validators['operation'].validate(contract['example'])
            assert contract['example']['kind'] == name
        inputs['crates/mesh-document/src/operation-contracts.json'] = digest(ROOT/'crates/mesh-document/src/operation-contracts.json')
        focused = requests([{'command':'describe_operation','operation':name} for name in sorted(names)], 'all-focused-operations')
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
        for name in NEW_OPERATIONS:
            item = next(item for item in focused if item['operation'] == name)
            assert item['schemas']['selection_operation'] is not None, name
        for name, schema in [('power-unit-program.json','program'),('assembly.json','assembly'),('export-options.json','glb_options')]:
            path = FIX/name
            validators[schema].validate(json.loads(path.read_text()))
            inputs[str(path.relative_to(ROOT))] = digest(path)
        request_count = 0
        if args.requests:
            paths = {p.with_suffix('') if p.suffix == '.gz' else p
                     for pattern in ['protocol.json', 'protocol.json.gz']
                     for p in args.requests.rglob(pattern)}
            assert paths, 'No workflow protocol logs found'
            for raw in sorted(paths):
                archive = raw.with_suffix('.json.gz')
                path = archive if archive.exists() else raw
                data = gzip.decompress(path.read_bytes()) if path.suffix == '.gz' else path.read_bytes()
                for record in json.loads(data):
                    validators['request'].validate(record['request'])
                    request_count += 1
                inputs[str(path.resolve().relative_to(ROOT))] = digest(path)
        examples = 0
        for guide in GUIDES:
            path = ROOT/f'docs/{guide}.md'
            for index, block in enumerate(re.findall(r'```json\n(.*?)\n```', path.read_text(), re.S)):
                value = json.loads(block)
                if 'version' in value and 'steps' in value:
                    validators['program'].validate(value)
                    requests([{'command':'apply','request_id':'documented-program','expected_revision':0,'commands':[{'command':'define_program','program':value}]}], f'{guide}-program-{index}')
                elif value.get('command') in {'apply_to_selection','define_component','remove_component'}:
                    validators['command'].validate(value)
                else:
                    validators['operation' if 'kind' in value else 'request'].validate(value)
                examples += 1
        for name in ['closed-path-features', 'edge-flanges', 'feature-patterns']:
            path = ROOT/f'docs/examples/{name}.jsonl'
            values = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
            for request in values:
                validators['request'].validate(request)
                for command in request.get('commands', []):
                    if command.get('command') == 'apply_to_selection':
                        validators['selection_operation'].validate(command['operation'])
            results = requests(values, name)
            for request, result in zip(values, results):
                if request['command'] == 'resolve':
                    assert result['references'], (name, request['name'], 'empty documented role')
            inputs[str(path.relative_to(ROOT))] = digest(path)
            examples += len(values)
        docs = [ROOT/p for p in ['README.md','AGENTS.md','docs/README.md','docs/agent-guide.md',
                'docs/parameterized-modeling.md','docs/implementation-plan.md','docs/verification-history.md']]
        docs += [ROOT/f'docs/{guide}.md' for guide in GUIDES]
        docs += sorted(FIX.glob('*.md'))
        links = module('doc_audit', ROOT/'artifacts/shell-finishing/verify-schema.py').doc_links(docs)
        (args.out/'executed-examples.json').write_text(json.dumps(execution_logs, indent=2)+'\n')
        (args.out/'local-links.json').write_text(json.dumps(links, indent=2)+'\n')
        report.update(status='pass', backend=cap['backend'], compiled_contracts_equal_checked_in_fixed_contracts=True, schema_count=len(schemas), operation_contract_count=len(names),
            focused_schema_count=focused_count, request_count=request_count, documented_examples=examples,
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
