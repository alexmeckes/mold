#!/usr/bin/env python3
"""Record the real default-GPU JSONL workflow; run after building mesh-cli --release."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--out', type=Path, default=FIXTURES / 'verified')
OUT = parser.parse_args().out.resolve()
if OUT.exists() and any(OUT.iterdir()):
    raise SystemExit(f'Refusing to overwrite existing evidence: {OUT}. Choose a new --out directory.')
OUT.mkdir(parents=True, exist_ok=True)
process = subprocess.Popen([str(ROOT / 'target/release/mesh-cli'), 'run'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
revision = 0
records = []


def call(request, success=True):
    global revision
    process.stdin.write(json.dumps(request) + '\n')
    process.stdin.flush()
    response = json.loads(process.stdout.readline())
    records.append({'request': request, 'ok': response['ok']})
    assert response['ok'] == success, response
    if success:
        result = response['result']
        revision = result.get('current_revision', result.get('revision', revision))
        return result
    return response


def apply(name, commands, success=True):
    return call({'command': 'apply', 'request_id': name, 'expected_revision': revision, 'commands': commands}, success)


def summary(state):
    m = state['mesh']
    return {k: m[k] for k in ['vertices', 'edges', 'faces', 'triangles', 'boundary_edges', 'components', 'euler_characteristic', 'signed_volume', 'bounds']}


def expected_volume():
    # Integrate rectangular horizontal sections of the two-segment top roundover.
    # The subsequent shear has determinant one.
    r = .25
    flange = 30 * 20 * (5 - r)
    for i in range(2):
        t0, t1 = i * math.pi / 4, (i + 1) * math.pi / 4
        a0, a1 = r * (1 - math.sin(t0)), r * (1 - math.sin(t1))
        area = lambda a: (30 - 2 * a) * (20 - 2 * a)
        flange += r * (math.cos(t0) - math.cos(t1)) * (area(a0) + 4 * area((a0 + a1) / 2) + area(a1)) / 6
    # Four-sided faceted countersink: 1.25 recess depth in the material and
    # 2.75 remaining bore depth, because the normal thickness is 5 * .8.
    hole = 2 * 1.25 / 3 * (1.875**2 + 1.875 * 1.25 + 1.25**2) + 2 * 1.25**2 * 2.75
    notch = 15 - 2 * r**2 * (1 - math.sqrt(2) / 2)
    return flange - 2 * hole - 180 + 490 - 140 - notch


try:
    start = time.monotonic()
    caps = call({'command': 'capabilities'})
    assert isinstance(caps['adapter'], dict)
    schema = call({'command': 'schema'})
    import jsonschema
    for name, contract in schema['contracts'].items():
        jsonschema.Draft202012Validator(schema['schemas']['operation']).validate(contract['example'])
    for value in schema['schemas'].values():
        jsonschema.Draft202012Validator.check_schema(value)
    program = json.loads((FIXTURES / 'duct-program.json').read_text())
    apply('duct', [{'command': 'define_program', 'program': program}])
    before = call({'command': 'inspect'})
    baseline = summary(before)
    assert baseline['boundary_edges'] == 0 and baseline['components'] == 1
    assert baseline['euler_characteristic'] == -4
    expected = expected_volume()
    assert abs(baseline['signed_volume'] - expected) < .001
    roles = {}
    for role in ['round.fillet_faces', 'left.head.wall', 'right.head.wall', 'notch.operand.solid.outer_walls']:
        refs = call({'command': 'resolve', 'name': role})['references']
        assert refs
        roles[role] = len(refs)
    rays = []
    for origin, direction in [([0, 0, 20], [0, 0, -1]), ([10, 6, 10.5], [0, -.6, -.8]), ([-10, 6, 10.5], [0, -.6, -.8]), ([14.5, .5, 20], [0, 0, -1]), ([13.5, .5, 20], [0, 0, -1])]:
        rays.append(call({'command': 'ray_cast', 'origin': origin, 'direction': direction}))
    assert all(r['hit'] is None for r in rays[:4])
    assert abs(rays[4]['hit']['point'][2] - 2.125) < 1e-6
    intersections = call({'command': 'intersections'})
    assert intersections['intersections'] == []
    rejection = apply('invalid_radius', [{'command': 'set_parameters', 'values': {'bore_radius': 2.5}}], False)
    assert call({'command': 'inspect'}) == before
    call({'command': 'save', 'path': str(OUT / 'document.json')})
    call({'command': 'load', 'path': str(OUT / 'document.json'), 'expected_revision': revision})
    assert call({'command': 'inspect'}) == before
    call({'command': 'export_obj', 'path': str(OUT / 'duct.obj')})
    call({'command': 'view', 'path': str(OUT / 'viewer.html')})
    apply('lengthen', [{'command': 'set_parameters', 'values': {'length': 16}}])
    changed = summary(call({'command': 'inspect'}))
    assert abs(changed['signed_volume'] - baseline['signed_volume'] - 28) < .001
    report = {'ok': True, 'adapter': caps['adapter'], 'backend': caps['backend'], 'baseline': baseline, 'lengthened': changed, 'expected_volume': expected, 'named_face_counts': roles, 'rays': rays, 'intersections': intersections, 'rejection': rejection, 'schema_examples_validated': len(schema['contracts']), 'schemas_validated': len(schema['schemas']), 'save_reopen_equal': True, 'continued_edit_after_reopen': True, 'invalid_radius_atomic': True, 'elapsed_seconds': time.monotonic() - start, 'requests': len(records)}
    (OUT / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    (OUT / 'requests.jsonl').write_text(''.join(json.dumps(record) + '\n' for record in records))
    print(json.dumps({'ok': True, 'baseline': baseline, 'elapsed_seconds': report['elapsed_seconds']}))
finally:
    process.terminate()
    process.wait()
