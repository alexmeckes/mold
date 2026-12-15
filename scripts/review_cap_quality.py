"""Compare cap policies on the retained handwheel; no timing or speed claim.

Run from the workspace root. Writes only to a fresh artifacts/local directory.
The default includes actual GPU execution; --reference-only explicitly omits it.
"""
import argparse
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import assess_mesh_quality, build_drawing, check_delivery_receipt
from mesh_kernel import Client
from mesh_program import ProgramDocument


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--reference-only', action='store_true')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    archive = ROOT / 'benchmarks/agent-modeling/confirmation-results/v7/c01-kernel.tar.gz'
    with tarfile.open(archive) as source:
        envelope = json.load(source.extractfile('initial/drawing.json'))
    work = Path(tempfile.mkdtemp(prefix='cap-quality-', dir=ROOT / 'artifacts/local'))
    print(work, flush=True)
    evidence = {'scope': 'Handwheel cap quality, unchanged archived physical checks; no speed claim',
                'binary_sha256': digest(binary), 'fixture_sha256': digest(archive),
                'policy': {'minimum_triangle_shape': .1}, 'runs': {}}
    cases = [('legacy_reference', 'legacy_first_ear', True),
             ('quality_reference', 'quality_ears_v1', True)]
    if not args.reference_only:
        cases.append(('quality_gpu', 'quality_ears_v1', False))
    baseline = None
    reference_quality = None
    for label, cap_policy, reference in cases:
        drawing = deepcopy(envelope['drawing'])
        if cap_policy != 'legacy_first_ear':
            drawing['cap_triangulation'] = cap_policy
        result = build_drawing(drawing, parameter_bounds=envelope['parameter_bounds'],
                               binary=binary, reference=reference, out=work / label)
        assert check_delivery_receipt(result['paths']['receipt'])['ok']
        assert result['verification']['submitted_export_from_second_fresh_process']
        assert result['export_checks']['self_intersections']['issue_count'] == 0
        with Client(binary, reference=reference) as client:
            if cap_policy == 'quality_ears_v1':
                capability = client.call({'command': 'capabilities'})['modeling_primitives']['plane_capped_profile']
                assert 'quality_ears_v1' in capability['cap_triangulation']['options']
                description = client.call({'command': 'describe_operation', 'operation': 'plane_capped_profile'})
                assert 'quality_ears_v1' in json.dumps(description)
            snapshot = ProgramDocument(client).load(result['paths']['native'])
            current = client.call({'command': 'get_mesh'})['mesh']
            assessment = assess_mesh_quality(client, evidence['policy'],
                                             expected_revision=snapshot['revision'])
            if baseline is None:
                baseline = deepcopy(current)
                fidelity = None
            else:
                assert current['vertices'] == baseline['vertices']
                fidelity = assess_mesh_quality(client, {
                    'maximum_sampled_distance': drawing['tolerance'],
                    'maximum_sampled_normal_deviation_degrees': 1e-4,
                }, expected_revision=snapshot['revision'], reference=baseline)
                assert fidelity['status'] == 'pass'
            expected = 'fail' if cap_policy == 'legacy_first_ear' else 'pass'
            assert assessment['status'] == expected
            report = assessment['inspection']['report']
            assert report['represented_triangles'] == 152
            if label == 'quality_reference':
                reference_quality = current
            elif label == 'quality_gpu':
                assert current == reference_quality
        native = json.loads(Path(result['paths']['native']).read_bytes())
        retained = native['payload']['content']['program']['definition']['steps'][0]['action']['params']
        assert retained.get('cap_triangulation', 'legacy_first_ear') == cap_policy
        evidence['runs'][label] = {
            'backend': result['verification']['backend'], 'adapter': result['verification']['adapter'],
            'cap_triangulation': cap_policy, 'assessment': assessment,
            'sampled_fidelity': fidelity,
            'unchanged_archived_export_checks_passed': True,
            'second_process_export': True, 'vertices_unchanged': current['vertices'] == baseline['vertices'],
            'obj_sha256': digest(Path(result['paths']['obj'])),
        }
        print(label, assessment['status'], report['triangle_shape']['min'], flush=True)
    evidence['gpu_reference_meshes_identical'] = not args.reference_only
    path = work / 'report.json'
    path.write_text(json.dumps(evidence, indent=2) + '\n')
    print(path, flush=True)


if __name__ == '__main__':
    main()
