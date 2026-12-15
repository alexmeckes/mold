"""Replay a disclosed local section edit using the public affine interface."""
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import tarfile

from mesh import check_delivery_receipt, transform_indexed_region

ROOT = Path(__file__).resolve().parents[3]
ARCHIVE = ROOT/'benchmarks/agent-modeling/post-v7-modeling/development-results/c02-kernel.tar.gz'
BINARY = ROOT/'target/release/mesh-cli'
GRADER = ROOT/'benchmarks/agent-modeling/confirmation-v7/grade.py'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    out = Path(tempfile.mkdtemp(prefix='indexed-transform-replay-', dir=ROOT/'artifacts/local'))
    source = out/'input-native.mesh.json'
    with tarfile.open(ARCHIVE) as archive:
        source.write_bytes(archive.extractfile('initial/native.mesh.json').read())
    source.chmod(0o444)
    angle = math.radians(17)
    matrix = [[math.cos(angle), -math.sin(angle), 0, 0],
              [math.sin(angle), math.cos(angle), 0, 0], [0, 0, 1, 0]]
    matrix_path = out/'matrix.json'
    matrix_path.write_text(json.dumps(matrix) + '\n')
    source_hash = digest(source)
    report = {'scope': 'Untimed replay of disclosed impeller revision through the public interface.',
              'source_sha256': source_hash, 'binary_sha256': digest(BINARY),
              'grader_sha256': digest(GRADER), 'matrix': matrix, 'runs': {}}
    for executor in ('reference', 'metal'):
        destination = out/executor
        if executor == 'reference':
            command = [sys.executable, '-m', 'mesh', 'transform-indexed-region',
                       '--source', str(source), '--step', 'body', '--group', 'section_2',
                       '--count', '4', '--matrix-file', str(matrix_path), '--tolerance', '1e-6',
                       '--binary', str(BINARY), '--out', str(destination), '--reference']
            run = subprocess.run(command, check=True, text=True, capture_output=True, cwd=ROOT)
            result = json.loads(run.stdout)
        else:
            result = transform_indexed_region(source, step='body', group='section_2', count=4,
                       matrix=matrix, tolerance=1e-6, binary=BINARY, out=destination)
        assert digest(source) == source_hash
        assert result['selected_vertex_count'] == 4
        assert result['changed_coordinate_count'] == 8
        assert result['unchanged_coordinate_count'] == 52
        assert check_delivery_receipt(result['paths']['receipt'])['ok']
        assert result['verification']['submitted_export_from_second_fresh_process']
        obj = Path(result['paths']['obj'])
        grade_path = destination/'external-grade.json'
        subprocess.run([sys.executable, str(GRADER), '--case', 'c02', '--stage', 'revised',
                        '--input', str(obj), '--out', str(grade_path)], check=True,
                       stdout=subprocess.DEVNULL)
        grade = json.loads(grade_path.read_text())
        assert grade['passed']
        report['runs'][executor] = {'passed': True, 'selected_vertices': 4,
            'changed_coordinates': 8, 'unchanged_coordinates': 52,
            'backend': result['verification']['backend'],
            'adapter': result['verification']['adapter'], 'obj_sha256': digest(obj),
            'receipt_checked': True, 'fresh_process_export': True, 'external_grade': grade}
    assert report['runs']['reference']['obj_sha256'] == report['runs']['metal']['obj_sha256']
    (out/'result.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'output': str(out), 'passed': True}))


if __name__ == '__main__':
    main()
