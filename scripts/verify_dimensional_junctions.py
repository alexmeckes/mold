#!/usr/bin/env python3
"""Freeze a dimensional acceptance manifest or audit a complete published mesh.

This offline oracle does not imply successful construction, Metal execution or
native recovery. Failed joint gates still write complete measurements/deltas.
"""
import argparse
import hashlib
from pathlib import Path

from check import ROOT, fresh_output, save
from dimensional_junction_oracles import acceptance_manifest, joint_quality, frozen_y_target_catalog
from full_profile_junction_oracles import frozen_targets, measure_frozen
from verify_full_profile_junctions import read
from verify_modeling_composition import load_program


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--baseline', type=Path, default=ROOT/'artifacts/surface-topology-transitions/workflow/reference/quality_transitioned/model.mesh.json.gz')
    parser.add_argument('--gates', type=Path, help='Explicit predeclared JSON gate object; record before candidate tuning')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    manifest = acceptance_manifest()
    save(folder/'acceptance-manifest.json', manifest)
    save(folder/'frozen-y-targets.json', frozen_y_target_catalog())
    if args.candidate is None:
        return
    retained = ROOT/'artifacts/surface-topology-transitions/workflow'
    paths = dict(source=retained/'reference/source/model.mesh.json.gz',
                 legacy=retained/'reference/legacy-cage/model.mesh.json.gz',
                 original=retained/'authored-surface-paths.jsonl',
                 finished=retained/'authored-path-finishing.jsonl')
    targets = frozen_targets(load_program(paths['original']), load_program(paths['finished']),
                             read(paths['legacy']), read(paths['source']))
    before = measure_frozen(read(args.baseline), targets)
    after = measure_frozen(read(args.candidate), targets)
    save(folder/'baseline-quality.json', before)
    save(folder/'candidate-quality.json', after)
    gates = read(args.gates) if args.gates else manifest['gates']
    report = joint_quality(before, after, gates)
    paths.update(baseline=args.baseline, candidate=args.candidate)
    if args.gates:
        paths['gates'] = args.gates
    report['input_sha256'] = {name:hashlib.sha256(path.read_bytes()).hexdigest()
                              for name, path in paths.items()}
    report['scope'] = 'offline original-panel finite represented quality only'
    save(folder/'report.json', report)
    if report['status'] != 'passed':
        raise SystemExit('joint quality gates failed; complete deltas saved in report.json')


if __name__ == '__main__':
    main()
