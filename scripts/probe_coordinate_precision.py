#!/usr/bin/env python3
"""Run the isolated Rust storage probe on the ten frozen constructed cages.

Requires root-built target/release/examples/coordinate_precision_probe. Writes only
into a NEW artifacts/local directory; retained inputs are decompressed unchanged.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/examples/coordinate_precision_probe'))
    args = parser.parse_args()
    root = Path.cwd().resolve()
    out = args.out.resolve()
    if not out.is_relative_to(root / 'artifacts/local'):
        parser.error('--out must be a fresh directory under artifacts/local')
    out.mkdir(parents=True, exist_ok=False)
    variants = ['baseline', 'width_minus', 'width_plus', 'depth_minus', 'depth_plus',
                'shoulder_radius_minus', 'shoulder_radius_plus',
                'blend_length_minus', 'blend_length_plus']
    base = Path('artifacts/dimensional-junction-modeling/runs')
    inputs = [(name, base / 'matrix-reference/reference' / f'{name}.mesh.json.gz') for name in variants]
    inputs.append(('angle_minus', base / 'angle-minus/reference/baseline.mesh.json.gz'))
    results = []
    for name, retained in inputs:
        compressed = retained.read_bytes()
        mesh = gzip.decompress(compressed)
        mesh_path = out / f'{name}.mesh.json'
        mesh_path.write_bytes(mesh)
        report_path = out / f'{name}.precision.json'
        with report_path.open('w') as stream:
            subprocess.run([str(args.binary.resolve()), str(mesh_path)], stdout=stream, check=True)
        report = json.loads(report_path.read_text())
        results.append({'variant': name, 'retained_input': str(retained),
                        'input_gzip_sha256': hashlib.sha256(compressed).hexdigest(),
                        'input_mesh_sha256': hashlib.sha256(mesh).hexdigest(),
                        'report': report_path.name,
                        'targets': len(report['targets']),
                        'scenarios': report['scenarios'],
                        'normal_conditioning_failures': report['normal_conditioning_failures'],
                        'ideal_orientation_failures': report['ideal_orientation_failures'],
                        'decimal_json_roundtrip_exact': report.get('decimal_json_roundtrip_exact'),
                        'full_candidate': report.get('full_candidate'),
                        'representable_control': report.get('representable_control')})
    summary = {'executor': 'standalone Rust CPU arithmetic; no GPU dispatch or publication',
               'binary_sha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
               'variants': results}
    (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')


if __name__ == '__main__':
    main()
