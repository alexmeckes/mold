#!/usr/bin/env python3
"""Audit retained organic character results without rerunning modeling."""
import argparse
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
REPORTS = ['topology-final', 'remesh-final', 'remesh-multipass-final',
           'deformation-final', 'schema-final']


def read(path):
    return json.loads(path.read_text())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error('--out must be fresh')
    reports = {name: read(HERE/name/'report.json') for name in REPORTS}
    binary = reports['deformation-final']['binary_sha256']
    for name, report in reports.items():
        assert report['status'] == 'pass', name
        assert report.get('binary_sha256', report.get('sha256')) == binary, name
    topology = reports['topology-final']
    for path, sha in topology['input_sha256'].items():
        if path == topology['binary']:
            continue  # The disposable build is identified by its recorded hash.
        relative = path.split('/artifacts/', 1)[1]
        assert digest(ROOT/'artifacts'/relative) == sha, path
    for name, driver in [('remesh-final', 'verify-remesh.py'),
                         ('remesh-multipass-final', 'verify-remesh-multipass.py'),
                         ('deformation-final', 'verify-deformation.py'),
                         ('schema-final', 'verify-schema.py')]:
        report = reports[name]
        assert report.get('driver_sha256', report.get('verifier_sha256')) == digest(HERE/driver), name
    meshes, predictions, ancestries, glbs, validations = [], [], [], [], []
    adapters = {}
    for name in REPORTS[:3]:
        cpu, gpu = HERE/name/'reference', HERE/name/'gpu'
        assert cpu.is_dir() and gpu.is_dir(), name
        for pattern, evidence in [('*-mesh.json', meshes), ('prediction.json', predictions),
                                  ('face-ancestry.json', ancestries)]:
            for path in sorted(cpu.rglob(pattern)):
                assert read(path) == read(gpu/path.relative_to(cpu)), path
                evidence.append(str(path.relative_to(HERE)))
        exports = sorted(cpu.rglob('*.glb'))
        assert exports, name
        for path in exports:
            other = gpu/path.relative_to(cpu)
            assert path.read_bytes() == other.read_bytes(), path
            glbs.append(str(path.relative_to(HERE)))
            for model in [path, other]:
                validation = read(Path(str(model)+'.validation.json'))
                assert validation['input_sha256'] == digest(model), model
                assert validation['issues']['numErrors'] == validation['issues']['numWarnings'] == 0, model
                validations.append(str(model.relative_to(HERE)))
        execution = list(gpu.rglob('evidence.json'))
        assert execution, name
        for path in execution:
            evidence = read(path)
            assert evidence['backend'] != 'explicit-reference', path
            assert evidence['adapter']['backend'] == 'Metal', path
            adapters[str(path.relative_to(HERE))] = evidence['adapter']
    skin = HERE/'deformation-final/skin'
    validation = read(skin/'gltf-validation.json')
    assert validation['issues']['numErrors'] == validation['issues']['numWarnings'] == 0
    assert digest(skin/'shoulder.glb') == reports['deformation-final']['skin']['artifact_sha256']['shoulder.glb']
    output = dict(
        status='pass', binary_sha256=binary, driver_sha256=digest(Path(__file__)),
        optimization='paused', mesh_pairs=len(meshes), prediction_pairs=len(predictions),
        ancestry_pairs=len(ancestries), byte_identical_static_glb_pairs=len(glbs),
        validated_static_glbs=len(validations), validated_skinned_glbs=1,
        mesh_evidence=meshes, prediction_evidence=predictions, ancestry_evidence=ancestries,
        glb_evidence=glbs, actual_gpu_adapters=adapters,
        report_sha256={str((HERE/name/'report.json').relative_to(ROOT)):
                       digest(HERE/name/'report.json') for name in REPORTS})
    args.out.write_text(json.dumps(output, indent=2)+'\n')
    print(json.dumps({k: v for k, v in output.items() if not isinstance(v, (dict, list))}, indent=2))


if __name__ == '__main__':
    main()
