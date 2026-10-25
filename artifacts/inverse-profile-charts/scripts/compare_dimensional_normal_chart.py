#!/usr/bin/env python3
"""Compare all frozen-mouth kernel inverses with independent numerical solutions.

Reports raw differences, not a substitute for kernel completeness certificates,
construction acceptance, or the unchanged original surface fidelity gates.
"""
import argparse
import hashlib
import math
from pathlib import Path
from check import fresh_output, save
from verify_full_profile_junctions import read


def compare(kernel, independent, fixture):
    """Require exact retained-source correspondence before measuring raw errors.

    Every frozen coordinate appears exactly once; generated IDs are only scoped
    addresses into this fixture. No nearest-point matching or sample omission is
    allowed, and all nine physical spans must remain present on every mouth.
    """
    expected = {}
    for section in independent['sections']:
        for index, sample in enumerate(section['samples']):
            expected[tuple(sample['source'])] = (section['name'], index, sample)
    assert len(expected) == 45, 'all 45 distinct frozen mouth positions required'
    rows = []
    seen = set()
    bands = []
    sections = kernel.get('all_inverse_samples', [])
    assert len(sections) == 3, 'three complete physical mouths required'
    expected_spans = [[0, 1], [1, 2], [2, 4], [4, 5], [5, 9], [9, 10], [10, 12], [12, 13], [13, 14]]
    for section in sections:
        samples = section['samples']
        assert len(samples) == 15
        spans = section['bands']['spans']
        assert spans == expected_spans, 'all original physical bands remain required'
        for (station, sample) in enumerate(samples):
            key = str(sample['vertex'])
            point = fixture['source']['vertices'][key]
            address = tuple(point)
            assert address in expected and address not in seen
            seen.add(address)
            (name, index, reference) = expected[address]
            assert reference['distinct_solution_count'] == 1
            row = dict(
                section=name, source_station=index, kernel_station=station,
                vertex=key, source=point,
            )
            if 'error' in sample:
                row['kernel_error'] = sample['error']
            else:
                other = reference['solutions'][0]
                reconstructed = [sample['baseline'][k] + sample['signed_depth'] * sample['normal'][k] for k in range(3)]
                row.update(
                    kernel_baseline=sample['baseline'],
                    independent_baseline=other['base'],
                    kernel_depth=sample['signed_depth'],
                    independent_depth=other['signed_relief'],
                    baseline_delta=math.dist(sample['baseline'], other['base']),
                    depth_delta=sample['signed_depth'] - other['signed_relief'],
                    normal_delta=math.dist(sample['normal'], other['normal']),
                    kernel_reported_reconstruction_residual=sample['reconstruction_residual'],
                    independently_checked_kernel_reconstruction=math.dist(reconstructed, point),
                    independent_reconstruction_residual=other['residual'],
                )
            rows.append(row)
        bands.append(dict(incoming=section['incoming'], spans=spans, source_vertices=[str(s['vertex']) for s in samples]))
    assert len(rows) == 45 and seen == set(expected)
    successes = [row for row in rows if 'kernel_error' not in row]
    return dict(
        scope=__doc__,
        required_samples=45,
        matched_samples=len(rows),
        kernel_inverse_successes=len(successes),
        band_validation=kernel.get('band_validation'),
        all_physical_bands=bands,
        samples=rows,
        max_baseline_delta=max((row['baseline_delta'] for row in successes), default=None),
        max_absolute_depth_delta=max((abs(row['depth_delta']) for row in successes), default=None),
        max_kernel_reconstruction=max(
            (row['independently_checked_kernel_reconstruction'] for row in successes),
            default=None,
        ),
        completeness=(
            'independent bounded-seed numerical comparison; '
            'kernel uniqueness/exclusion certification is separate'
        ),
    )



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('kernel', 'independent', 'fixture', 'out'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    report = compare(read(args.kernel), read(args.independent), read(args.fixture))
    report['input_sha256'] = {}
    for name in ('kernel', 'independent', 'fixture'):
        report['input_sha256'][name] = hashlib.sha256(getattr(args, name).read_bytes()).hexdigest()
    save(folder / 'report.json', report)

if __name__ == '__main__':
    main()
