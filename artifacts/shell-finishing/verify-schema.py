#!/usr/bin/env python3
"""Validate the current shell finishing CLI catalogue and local documentation links.

Use /tmp/geometry-schema-venv/bin/python (jsonschema installed), from any cwd.
Evidence is immutable: choose a NEW --out directory for every recorded attempt.
This is syntactic/schema evidence; fixture geometry execution is verified separately.
"""
import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path
from urllib.parse import unquote, urlsplit

import jsonschema

ROOT = Path(__file__).resolve().parents[2]
FIX = Path(__file__).resolve().parent


def load(path):
    return json.loads(path.read_text())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def kinds(schema):
    return {v['properties']['kind']['const'] for v in schema['oneOf']}


def doc_links(files):
    checked = []
    for file in files:
        text = file.read_text()
        # Inline links/images and reference definitions; omit fenced examples.
        text = re.sub(r'^```[^\n]*\n.*?^```\s*$', '', text, flags=re.M | re.S)
        destinations = re.findall(r'!?\[[^\]\n]*\]\(\s*(<[^>]+>|[^\s)]+)', text)
        destinations += re.findall(r'^\s*\[[^\]\n]+\]:\s*(<[^>]+>|\S+)', text, flags=re.M)
        for raw in destinations:
            dest = raw.strip('<>')
            parsed = urlsplit(dest)
            if parsed.scheme or parsed.netloc or dest.startswith('//'):
                continue
            target = (file.parent / unquote(parsed.path)).resolve() if parsed.path else file
            assert target.exists(), f'Broken link: {file.relative_to(ROOT)} -> {dest}'
            if parsed.fragment and target.is_file() and target.suffix == '.md':
                body = target.read_text()
                anchors = set(re.findall(r'(?:id|name)=[\"\']([^\"\']+)', body))
                occurrences = {}
                for title in re.findall(r'^#{1,6}\s+(.+?)\s*#*$', body, flags=re.M):
                    slug = re.sub(r'[^\w\- ]', '', title.lower().replace('`', ''))
                    slug = slug.replace(' ', '-')
                    count = occurrences.get(slug, 0)
                    occurrences[slug] = count + 1
                    anchors.add(slug + (f'-{count}' if count else ''))
                assert unquote(parsed.fragment) in anchors, f'Broken anchor: {file.relative_to(ROOT)} -> {dest}'
            checked.append({'source': str(file.relative_to(ROOT)), 'target': dest})
    return checked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--cli', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--requests', action='append', type=Path, default=[], help='Additional JSON/JSONL raw request or {request: ...} log')
    args = parser.parse_args()
    cli = args.cli.resolve()
    out = args.out.resolve()
    if out.exists() and any(out.iterdir()):
        raise SystemExit('Choose a fresh evidence output directory; existing evidence is never overwritten')
    invocation = subprocess.run([str(cli), 'run', '--reference'], input='{"command":"capabilities"}\n{"command":"schema"}\n', text=True, capture_output=True, check=True, cwd=ROOT)
    records = [json.loads(line) for line in invocation.stdout.splitlines()]
    assert len(records) == 2 and all(r['ok'] for r in records), records
    cap, bundle = [r['result'] for r in records]
    assert 'shell_finishing_v1' in cap['document_capabilities'], 'Release binary is stale: shell_finishing_v1 is missing'
    assert 'copies' in bundle['contracts']['curve_repeat']['face_roles'], 'Release binary is stale: curve_repeat copies role is missing'
    schemas = bundle['schemas']
    assert len(schemas) == 18, len(schemas)
    assert {'surface_path_report', 'projection_report', 'request'} <= schemas.keys(), 'Incomplete detailing schema bundle'
    for schema in schemas.values():
        jsonschema.Draft202012Validator.check_schema(schema)
    validators = {key: jsonschema.Draft202012Validator(schema) for key, schema in schemas.items()}
    operation_names = kinds(schemas['operation'])
    assert operation_names == set(bundle['contracts'])
    assert len(operation_names) == 52, len(operation_names)
    for name, contract in bundle['contracts'].items():
        assert contract['selection'] and contract['constraints'] and isinstance(contract['face_roles'], list), name
        validators['operation'].validate(contract['example'])
        assert contract['example']['kind'] == name
    definitions = schemas['operation']['$defs']
    game_names = kinds(definitions['Surface']) | kinds(definitions['Edit']) | (kinds(definitions['GameOperation']) - {'create', 'edit'})
    assert game_names == set(bundle['game_contracts'])
    assert len(game_names) == 36, len(game_names)
    for name, contract in bundle['game_contracts'].items():
        assert isinstance(contract['constraints'], str) and contract['constraints'], name
        assert isinstance(contract['face_roles'], list), name
    checked_inputs = []
    for path, schema_name in [(FIX / 'shoulder-program.json', 'program'), (FIX / 'assembly.json', 'assembly'), (FIX / 'export-options.json', 'glb_options')]:
        validators[schema_name].validate(load(path))
        checked_inputs.append({'path': str(path.relative_to(ROOT)), 'schema': schema_name, 'sha256': digest(path)})
    requests = [
        {'command': 'project_surface_path', 'selection': 'body_part.faces', 'path': [[-.5, 0, 1], [.5, 0, 1]], 'closed': False, 'direction': [0, 0, -1], 'max_distance': 2},
        {'command': 'inspect_projection', 'selection': 'body_part.faces', 'points': [[0, 0, 1]], 'projection': {'kind': 'directional', 'direction': [0, 0, -1]}, 'max_distance': 2, 'normal_policy': 'interpolated_smooth', 'ambiguity': 'canonical'},
        {'command': 'apply', 'request_id': 'shoulder-schema-sample', 'expected_revision': 0, 'commands': [{'command': 'define_program', 'program': load(FIX / 'shoulder-program.json')}]},
    ]
    validated_document_actions = 0
    blocks = re.findall(r'```json\n(.*?)\n```', (ROOT / 'docs/shell-finishing.md').read_text(), flags=re.S)
    for block in blocks:
        value = json.loads(block)
        if 'command' in value:
            requests.append(value)
        else:
            validators['program'].validate({'version': 1, 'parameters': {}, 'steps': [{'name': 'documented_action', 'action': value}]})
            validated_document_actions += 1
    request_files = sorted((ROOT / 'docs/examples').glob('*.jsonl')) + args.requests
    for path in request_files:
        path = path.resolve()
        values = [json.loads(line) for line in path.read_text().splitlines() if line.strip()] if path.suffix == '.jsonl' else load(path)
        if not isinstance(values, list):
            values = [values]
        for value in values:
            requests.append(value.get('request', value))
        checked_inputs.append({'path': str(path.relative_to(ROOT)), 'schema': 'request', 'sha256': digest(path), 'count': len(values)})
    for request in requests:
        validators['request'].validate(request)
    changed = subprocess.check_output(['git', 'diff', '--name-only', '--', '*.md'], cwd=ROOT, text=True).splitlines()
    untracked = subprocess.check_output(['git', 'ls-files', '--others', '--exclude-standard', '--', '*.md'], cwd=ROOT, text=True).splitlines()
    docs = sorted({ROOT / p for p in changed + untracked if (ROOT / p).is_file()})
    links = doc_links(docs)
    report = {
        'status': 'pass', 'scope': 'syntax, catalogue completeness and local Markdown links; no geometry execution claim',
        'backend': cap['backend'], 'cli_sha256': digest(cli), 'driver_sha256': digest(Path(__file__)),
        'git_head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        'capabilities': cap['document_capabilities'], 'schema_count': len(schemas), 'schema_names': sorted(schemas),
        'operation_contract_count': len(operation_names), 'game_contract_count': len(game_names),
        'validated_request_count': len(requests), 'validated_document_action_count': validated_document_actions, 'validated_inputs': checked_inputs,
        'documentation_files': [str(p.relative_to(ROOT)) for p in docs], 'local_link_count': len(links),
    }
    out.mkdir(parents=True, exist_ok=True)
    for name, value in [('schema.json', bundle), ('report.json', report), ('local-links.json', links), ('request-samples.json', requests)]:
        with (out / name).open('x') as file:
            file.write(json.dumps(value, indent=2) + '\n')
    with (out / 'cli-stderr.log').open('x') as file:
        file.write(invocation.stderr)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
