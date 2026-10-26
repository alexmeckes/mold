#!/usr/bin/env python3
"""Copy exact retained reconstruction controls, changing only frame semantics."""
import argparse
import copy
from pathlib import Path
from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read
from prepare_precise_reconstruction import resolved_operation
from verify_precise_dimensional_panel import digest


def prepare(fixture):
    retained = ROOT/'artifacts/reference-guided-reconstruction'/fixture
    config = read(retained/'operations.json.gz')
    source = read(retained/'source.mesh.json.gz')
    operation = resolved_operation(config['operation'])
    updated = copy.deepcopy(operation)
    updated['params']['frame_mode'] = 'orientation'
    proof = copy.deepcopy(updated)
    del proof['params']['frame_mode']
    assert proof == operation
    return source, updated, dict(
        fixture=fixture, source_sha256=digest(source),
        retained_operation_sha256=digest(operation),
        orientation_operation_sha256=digest(updated),
        only_change='params.frame_mode=orientation',
        source_f64_and_authored_constraints_and_solver_bounds_exact=True,
        frozen_gate_samples=2890 if fixture == 'original' else 1156,
        frozen_gate='unchanged; exactly one CC pass; unexecuted until publication')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture', choices=['original','y'], required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    out = fresh_output(args.out)
    source, operation, proof = prepare(args.fixture)
    save(out/'source.mesh.json', source)
    save(out/'operations.json', dict(source_path=str((out/'source.mesh.json').resolve()), operation=operation))
    save(out/'authoring-proof.json', proof)


if __name__ == '__main__':
    main()
