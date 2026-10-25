#!/usr/bin/env python3
"""Actual-kernel finite subdivision comparison of old and structured leaf caps.

Writes only to a fresh directory under artifacts/local. Uses CPU reference
execution explicitly; no GPU, analytic-limit or performance claim is made.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

from curved_profile_metrics import hermite, measure

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    if not out.is_relative_to(ROOT / 'artifacts' / 'local'):
        parser.error('--out must be a fresh directory under artifacts/local')
    out.mkdir(parents=True, exist_ok=False)
    sources = ['scripts/verify_blended_end_quality.py', 'scripts/curved_profile_metrics.py',
               'scripts/profile_transition_metrics.py',
               'crates/mesh-model/tests/blended_end_review.rs',
               'crates/mesh-model/src/quad_profile_network.rs',
               'crates/mesh-model/src/quad_profile_network/end_blend.rs',
               'crates/mesh-model/src/quad_profile_network/shoulder.rs']
    sources.extend(['crates/mesh-model/src/quad_profile_network/blended.rs',
                    'crates/mesh-model/src/quad_profile_network/contour.rs',
                    'Cargo.lock', 'rust-toolchain.toml'])
    source_hashes_before = {name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in sources}
    command = ['cargo', 'test', '--locked', '--release', '-p', 'mesh-model',
               '--test', 'blended_end_review', '--', '--nocapture']
    env = dict(os.environ, CARGO_PROFILE_RELEASE_LTO='off', MESH_END_REVIEW_OUT=str(out))
    result = subprocess.run(command, cwd=ROOT, env=env, text=True,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
    (out / 'kernel-tests.log').write_text(result.stdout)
    if result.returncode:
        raise SystemExit(f'Kernel checks failed; see {out / "kernel-tests.log"}')
    reports = []
    for sign, depth in [('rib', .25), ('channel', -.25)]:
        meshes = {name: json.loads((out / file).read_text()) for name, file in [
            ('old_zero_rows', f'old-{sign}-0-rows.json'),
            ('old_one_row', f'old-{sign}-1-rows.json'),
            ('structured_zero_rows', f'new-{sign}-0-rows.json')]}
        for end, root, direction in [('lower', -2.625, -1), ('upper', -1.625, 1)]:
            for band, width, lo, hi, samples in [
                ('retained_floor', .21875, .015625, .234375, 25),
                ('whole_floor', .24, .00390625, .24609375, 41),
                ('walls_and_floor', .30859375, .00390625, .24609375, 41),
                ('root_band', .30859375, -.0625, .0625, 41),
            ]:
                y0, y1 = sorted([root + direction * lo, root + direction * hi])
                region = dict(name=f'{end}_{band}', x_min=-width, x_max=width,
                              y_min=y0, y_max=y1, nx=samples, ny=samples)

                def target(x, y):
                    across = abs(x)
                    if across <= .25:
                        transverse = depth
                    elif across <= .28125:
                        transverse = depth * (1 - (across - .25) / .03125 * .25)
                    elif across <= .3125:
                        transverse = depth * .75 * (.3125 - across) / .03125
                    else:
                        transverse = 0.
                    t = min(1., max(0., direction * (y - root) / .25))
                    return transverse * hermite(t, 0., 0.)

                values = {name: measure(mesh, region, target) for name, mesh in meshes.items()}
                reports.append(dict(sign=sign, region=region, metrics=values,
                                    structured_minus_old_one={
                                        k: values['structured_zero_rows'][k] - values['old_one_row'][k]
                                        for k in values['old_one_row'] if k != 'samples'}))
    source_hashes_after = {name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in sources}
    if source_hashes_after != source_hashes_before:
        raise SystemExit('Source inputs changed during kernel evaluation; rerun in a fresh directory')
    hashes = dict(source_hashes_before)
    hashes.update({file.name: hashlib.sha256(file.read_bytes()).hexdigest()
                   for file in out.glob('*.json')})
    report = dict(metric_version=1, executor='explicit mesh-model CPU reference evaluator',
                  subdivision='one actual kernel Catmull-Clark pass, unchanged f32 bounds',
                  command=command, source_and_input_sha256=hashes,
                  target=dict(kind='same physical piecewise transverse profile × Hermite fade',
                              depth_magnitude=.25, floor_half_width=.25,
                              outer_half_width=.3125, wall_knot=[.03125, .1875],
                              taper_length=.25, body_slope=0., tip_slope=0.,
                              floor_collar=.09375, shoulder_collar=.03125),
                  comparison='old zero/one annular row and new fixed longitudinal rail sampling with zero annular rows',
                  limitations='finite triangulated surfaces and physical normal stencils, not continuous extrema or analytic limit continuity; raw variation may regress; no shell/bend or GPU claim',
                  regions=reports)
    (out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    for entry in reports:
        if entry['sign'] == 'rib' and entry['region']['name'].startswith('lower'):
            old, new = (entry['metrics'][key] for key in ['old_one_row', 'structured_zero_rows'])
            print(f"{entry['region']['name']}: RMS/max normal {old['normal_error_rms_degrees']:.5f}/{old['normal_error_max_degrees']:.5f} -> {new['normal_error_rms_degrees']:.5f}/{new['normal_error_max_degrees']:.5f} degrees")
    print(out / 'report.json')


if __name__ == '__main__':
    main()
