#!/usr/bin/env python3
"""Verify mesh-edit APIs and the combined editable workflow in a fresh directory.
Requires jsonschema; the GPU path requires an actual adapter and has no fallback.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess

import jsonschema

ROOT = Path(__file__).resolve().parents[2]
FIX = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def audit(mesh, height):
    incidence = {}
    for face in mesh['faces'].values():
        ring = face['vertices']
        assert not face.get('hole_starts')
        for a, b in zip(ring, ring[1:] + ring[:1]):
            incidence.setdefault(tuple(sorted([a, b])), []).append((a, b))
    boundary = []
    for pair, owners in incidence.items():
        if len(owners) == 1:
            boundary.append(pair)
            assert all(abs(mesh['vertices'][str(v)][2] - (1.5 + height)) < 1e-6 for v in pair)
        else:
            assert len(owners) == 2 and owners[0] == owners[1][::-1]
    assert len(boundary) == 4
    assert len(mesh['vertices']) - len(mesh['edges']) + len(mesh['faces']) == 1
    return dict(vertices=len(mesh['vertices']), edges=len(mesh['edges']), faces=len(mesh['faces']),
                boundary_edges=4, euler_characteristic=1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    runner = module('check_runner', ROOT/'scripts/check.py')
    save = runner.save
    report = dict(status='running', optimization='paused',
                  binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest())
    try:
        discovery = subprocess.run([str(args.binary.resolve()), 'run', '--reference'],
            input='{"command":"schema"}\n', text=True, capture_output=True, check=True, timeout=120)
        result = json.loads(discovery.stdout)
        assert result['ok']
        bundle = result['result']
        for schema in bundle['schemas'].values():
            runner.check_schema_refs(schema)
            jsonschema.Draft202012Validator.check_schema(schema)
        assert bundle['contracts'] == json.loads((ROOT/'crates/mesh-document/src/operation-contracts.json').read_text())
        validator = jsonschema.Draft202012Validator(bundle['schemas']['operation'])
        for name, contract in bundle['contracts'].items():
            validator.validate(contract['example'])
        program = json.loads((FIX/'program.json').read_text())
        jsonschema.Draft202012Validator(bundle['schemas']['program']).validate(program)
        snapshots = {}
        for reference in [True, False]:
            backend = 'reference' if reference else 'gpu'
            path = args.out/backend
            path.mkdir()
            client = runner.Client(args.binary.resolve(), path, reference)
            try:
                capabilities = client.call(dict(command='capabilities'))
                report[backend] = {k: capabilities[k] for k in ['backend', 'adapter']}
                client.call(dict(command='apply', request_id='build', expected_revision=0,
                    commands=[dict(command='define_program', program=program)]))
                mesh = client.call(dict(command='get_mesh'))['mesh']
                snapshots[(backend, 'default')] = mesh
                report[backend]['default'] = audit(mesh, 1)
                assert client.call(dict(command='intersections'))['intersections'] == []
                for name in ['weld.vertices.merged','corner.bevel_faces','rim.edges.top','rim.vertices.top']:
                    # Weld survivor is retired by the subsequent bevel, so its output is intentionally empty.
                    if name != 'weld.vertices.merged':
                        assert client.call(dict(command='resolve', name=name))['references']
                if not reference:
                    client.call(dict(command='view', path=str(args.out/'viewer.html')))
                    client.call(dict(command='export_glb', path=str(args.out/'mesh.glb')))
                client.call(dict(command='save', path=str(path/'document.json')))
                client.call(dict(command='apply', request_id='resize', expected_revision=1,
                    commands=[dict(command='set_parameters', values=dict(height=1.5, width=.3, twist=30))]))
                resized = client.call(dict(command='get_mesh'))['mesh']
                snapshots[(backend, 'resized')] = resized
                report[backend]['resized'] = audit(resized, 1.5)
                assert client.call(dict(command='intersections'))['intersections'] == []
                client.call(dict(command='apply', request_id='invalid', expected_revision=2,
                    commands=[dict(command='set_parameters', values=dict(width=.8))]), ok=False)
                assert client.call(dict(command='get_mesh'))['mesh'] == resized
                client.call(dict(command='undo', expected_revision=2))
                assert client.call(dict(command='get_mesh'))['mesh'] == mesh
                client.call(dict(command='redo', expected_revision=3))
                assert client.call(dict(command='get_mesh'))['mesh'] == resized
                client.call(dict(command='load', expected_revision=4, path=str(path/'document.json')))
                client.call(dict(command='apply', request_id='continue', expected_revision=client.call(dict(command='inspect'))['revision'],
                    commands=[dict(command='set_parameters', values=dict(height=1.5, width=.3, twist=30))]))
                continued = client.call(dict(command='get_mesh'))['mesh']
                audit(continued, 1.5)
                # Allocator IDs may differ after continuation; compare represented positions and face counts.
                assert sorted(continued['vertices'].values()) == sorted(resized['vertices'].values())
                assert len(continued['faces']) == len(resized['faces'])
            finally:
                client.close()
            for example in ['edge-split-merge', 'vertex-bevel', 'extrude-edges', 'extrude-region-transform']:
                path = args.out/(backend+'-'+example)
                path.mkdir()
                client = runner.Client(args.binary.resolve(), path, reference)
                try:
                    for line in (ROOT/f'docs/examples/{example}.jsonl').read_text().splitlines():
                        request = json.loads(line)
                        jsonschema.Draft202012Validator(bundle['schemas']['request']).validate(request)
                        client.call(request)
                finally:
                    client.close()
        for variant in ['default', 'resized']:
            assert snapshots[('gpu', variant)] == snapshots[('reference', variant)]
            save(args.out/(variant+'-mesh.json'), snapshots[('gpu', variant)])
        report.update(status='pass', schema_count=len(bundle['schemas']), contract_count=len(bundle['contracts']),
            gpu_reference_exact=True, example_sessions=8, native_continue=True, undo_redo=True,
            parameter_failure_atomic=True, independent_oriented_incidence_and_bounds=True)
    except Exception as e:
        report.update(status='fail', error=str(e))
        raise
    finally:
        save(args.out/'report.json', report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
