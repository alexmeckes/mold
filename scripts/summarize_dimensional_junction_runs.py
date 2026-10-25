#!/usr/bin/env python3
"""Compare complete independently executed reference/Metal workflow directories."""
import argparse
import hashlib
from pathlib import Path
from check import fresh_output, save
from verify_full_profile_junctions import read


def compare(paths,reports):
    labels = {name:{p.name[:-len('.mesh.json')] for p in path.glob('*.mesh.json')
                    if p.name != 'source.mesh.json'} for name,path in paths.items()}
    common = sorted(labels['reference'] & labels['gpu'])
    comparison = dict(compared_labels=common,
        missing_reference_labels=sorted(labels['gpu']-labels['reference']),
        missing_gpu_labels=sorted(labels['reference']-labels['gpu']),
        indexed_mesh_mismatches=[],glb_byte_mismatches=[])
    for label in common:
        if read(paths['reference']/(label+'.mesh.json')) != read(paths['gpu']/(label+'.mesh.json')):
            comparison['indexed_mesh_mismatches'].append(label)
        a,b = [paths[name]/(label+'.glb') for name in ('reference','gpu')]
        if not a.exists() or not b.exists() or a.read_bytes() != b.read_bytes():
            comparison['glb_byte_mismatches'].append(label)
    expected = {}
    cages = ['baseline']+[dimension+'_'+sign for dimension in ('width','depth','shoulder_radius','blend_length') for sign in ('minus','plus')]
    for name,report in reports.items():
        expected[name] = sorted(label for cage in cages for label in (cage,'quality_'+cage,'shell_'+cage,'smooth_'+cage) if label in report)
    comparison['missing_reported_exports'] = {name:sorted(set(expected[name])-labels[name]) for name in paths}
    missing = any(comparison[key] for key in ('missing_reference_labels','missing_gpu_labels','indexed_mesh_mismatches')) or any(comparison['missing_reported_exports'].values())
    indexed_parity = bool(common) and not missing
    glb_parity = indexed_parity and not comparison['glb_byte_mismatches']
    return comparison,indexed_parity,glb_parity


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', required=True, type=Path)
    parser.add_argument('--gpu', required=True, type=Path)
    parser.add_argument('--fixture', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    paths = dict(reference=args.reference, gpu=args.gpu)
    reports = {name:read(path/'report.json') for name,path in paths.items()}
    fixture = read(args.fixture)
    assert all(read(path.parent/'fixture.json') == fixture for path in paths.values()), 'input run fixture differs from supplied fixture'
    hashes = {report['binary_sha256'] for report in reports.values()}
    assert len(hashes) == 1, 'different immutable executables'
    comparison,indexed_parity,glb_parity = compare(paths,reports)
    common = comparison['compared_labels']
    failed = not indexed_parity or not glb_parity or any(report['status'] != 'passed' for report in reports.values())
    save(folder/'summary.json',dict(status='failed' if failed else 'passed',
        binary_sha256=next(iter(hashes)),fixture_sha256=hashlib.sha256(args.fixture.read_bytes()).hexdigest(),
        backend_parity=indexed_parity,glb_byte_parity=glb_parity,
        backend_comparison=comparison,full_milestone_acceptance=False,
        scope='independent executions compared without rerunning geometry; original-panel gates remain mandatory',
        source_directories={name:str(path.resolve()) for name,path in paths.items()},
        required_stage_failures={name:report['required_stage_failures'] for name,report in reports.items()},
        executors={name:report['executor'] for name,report in reports.items()},
        rejection_atomic={name:report.get('rejection_atomic') for name,report in reports.items()}))
    print('Compared',len(common),'complete indexed meshes; status', 'failed' if failed else 'passed')


if __name__ == '__main__':
    main()
