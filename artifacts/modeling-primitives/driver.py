"""Record actual-GPU API acceptance. Refuses to overwrite prior evidence."""
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(__file__).resolve().parent


class Session:
    def __init__(self, name):
        self.name = name
        self.out = OUT / name
        self.out.mkdir(exist_ok=False)
        self.commands = (self.out / 'commands.jsonl').open('x')
        self.responses = (self.out / 'responses.jsonl').open('x')
        self.stderr = (self.out / 'stderr.log').open('x')
        self.p = subprocess.Popen([str(ROOT / 'target/release/mesh-cli'), 'run'], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=self.stderr, text=True, bufsize=1)
        self.revision = self.requests = self.rejections = 0
        self.evidence = {}

    def send(self, command, reject=False):
        self.requests += 1
        line = json.dumps(command, separators=(',', ':')) + '\n'
        self.commands.write(line)
        self.commands.flush()
        self.p.stdin.write(line)
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        self.responses.write(line)
        self.responses.flush()
        assert line, 'CLI exited; stderr retained'
        response = json.loads(line)
        if reject:
            assert not response['ok'], response
            self.rejections += 1
            return response
        assert response['ok'], response
        result = response['result']
        self.revision = result.get('current_revision', result.get('revision', self.revision))
        return result

    def apply(self, name, command, reject=False):
        return self.send({'command': 'apply', 'request_id': name, 'expected_revision': self.revision,
                          'commands': [command]}, reject)

    def inspect(self):
        s = self.send({'command': 'inspect'})
        m = s['mesh']
        assert len(m['vertex_details']) == m['vertices']
        assert len(m['edge_details']) == m['edges']
        assert len(m['face_details']) == m['faces']
        assert s['program'] is not None
        return s

    def verify_enclosure(self, label, width, height, wall, floor):
        s = self.inspect()
        m = s['mesh']
        area = width * 6 - 2
        perimeter = 2 * width + 4 + 4 * math.sqrt(2)
        inner = area - perimeter * wall + 8 * math.tan(math.pi / 8) * wall**2
        expected = area * height - inner * (height - floor) + 2 * (1.3 - floor) + 6 * floor
        assert abs(m['signed_volume'] - expected) < 2e-4
        assert (m['components'], m['boundary_edges'], m['euler_characteristic']) == (1, 0, -2)
        assert not self.send({'command': 'intersections'})['intersections']
        for x in (-(width / 2 + 1), width / 2 + 1):
            assert self.send({'command': 'ray_cast', 'origin': [x, 0, 10], 'direction': [0, 0, -1]})['hit'] is None
        for x, z in [(0, floor), (-3, 1.3), (3, 1.3)]:
            hit = self.send({'command': 'ray_cast', 'origin': [x, 0, 10], 'direction': [0, 0, -1]})['hit']
            assert abs(hit['point'][2] - z) < 1e-5
        hit = self.send({'command': 'ray_cast', 'origin': [0, 0, 1.5], 'direction': [0, 1, 0]})['hit']
        assert abs(hit['point'][1] - (3 - wall)) < 1e-5
        groups = {}
        for role in ['cavity.operand.rise.bottom', 'cavity.operand.rise.outer_walls', 'walls.operand.rise.top',
                     'base.hole_walls.left_slot', 'base.hole_walls.right_slot']:
            refs = self.send({'command': 'resolve', 'name': role})['references']
            assert refs
            groups[role] = len(refs)
        floor_ids = {r['id'] for r in s['outputs']['cavity.operand.rise.bottom']['entities']}
        for face in m['face_details']:
            if face['id'] in floor_ids:
                assert face['material'] == 2
                assert all(abs(m['vertex_details'][str(v)][2] - floor) < 1e-6 for v in face['vertices'])
        self.evidence[label] = {'analytic_volume': expected, 'observed_volume': m['signed_volume'],
                                'named_groups': groups, 'topology': {k: m[k] for k in ['vertices', 'edges', 'faces', 'triangles', 'components', 'boundary_edges', 'euler_characteristic']}}
        return s

    def run(self):
        caps = self.send({'command': 'capabilities'})
        assert caps['backend'] != 'explicit-reference' and caps['adapter']
        for op in ['profile_offset', 'hollow_extrude', 'closed_sweep', 'chamfer_network', 'deform']:
            assert op in caps['operations']
        self.evidence['backend'] = caps['backend']
        self.evidence['adapter'] = caps['adapter']
        self.apply('define', {'command': 'define_program', 'program': json.loads((OUT / (self.name + '-program.json')).read_text())})
        if self.name == 'enclosure':
            initial = self.verify_enclosure('initial', 10, 3, .5, .5)
            old = self.send({'command': 'resolve', 'name': 'cavity.operand.rise.bottom'})['references'][0]
            self.apply('resize', {'command': 'set_parameters', 'values': {'width': 11, 'height': 3.5, 'wall': .6, 'floor': .6}})
            changed = self.verify_enclosure('resized', 11, 3.5, .6, .6)
            self.send({'command': 'check_ref', 'reference': old}, reject=True)
            for name, wall in [('zero_wall', 0), ('collapsed_wall', 3)]:
                error = self.apply(name, {'command': 'set_parameters', 'values': {'wall': wall}}, reject=True)
                assert self.inspect() == changed
                self.evidence[name] = error['diagnostic']
            self.send({'command': 'undo', 'expected_revision': self.revision})
            assert self.inspect()['mesh'] == initial['mesh']
            self.send({'command': 'redo', 'expected_revision': self.revision})
            assert self.inspect()['mesh'] == changed['mesh']
        state = self.inspect()
        m = state['mesh']
        assert m['boundary_edges'] == 0 and m['components'] == 1 and m['signed_volume'] > 0
        assert m['euler_characteristic'] == {'enclosure': -2, 'gasket': 0}.get(self.name, 2)
        native = str(self.out / 'document.json')
        self.send({'command': 'save', 'path': native})
        self.send({'command': 'load', 'path': native, 'expected_revision': self.revision})
        assert self.inspect() == state
        if self.name == 'enclosure':
            self.apply('reopened_edit', {'command': 'set_parameters', 'values': {'height': 3.25}})
            state = self.verify_enclosure('reopened_regeneration', 11, 3.25, .6, .6)
        for command, suffix in [('save', 'json'), ('export_obj', 'obj'), ('view', 'html')]:
            self.send({'command': command, 'path': str(self.out / ('document.' + suffix))})
        if self.name == 'enclosure':
            self.send({'command': 'import_obj', 'path': str(self.out / 'document.obj'), 'expected_revision': self.revision})
            imported = self.send({'command': 'inspect'})['mesh']
            assert imported['boundary_edges'] == 0 and imported['euler_characteristic'] == -2
            assert abs(imported['signed_volume'] - state['mesh']['signed_volume']) < 1e-5
        self.evidence['closed_and_native_roundtrip'] = True
        self.evidence['api_geometry_and_program_readable'] = True

    def close(self):
        self.p.stdin.close()
        self.p.wait(timeout=60)
        for f in (self.commands, self.responses, self.stderr):
            f.close()


def main():
    if (OUT / 'report.json').exists() or any((OUT / n).exists() for n in ['enclosure', 'cup', 'gasket', 'chamfer', 'deform']):
        raise SystemExit('Existing evidence retained; archive before rerunning or use integration tests.')
    results = {}
    failed = False
    for name in ['enclosure', 'cup', 'gasket', 'chamfer', 'deform']:
        s = Session(name)
        failure = None
        try:
            s.run()
        except Exception as e:
            failure = str(e)
            failed = True
        finally:
            s.close()
        results[name] = {'ok': failure is None, 'requests': s.requests, 'intentional_rejections': s.rejections,
                         'failure': failure, 'evidence': s.evidence}
        print(json.dumps({'fixture': name, 'ok': failure is None, 'requests': s.requests, 'failure': failure}), flush=True)
    report = {'ok': not failed, 'scope': 'Functional API acceptance only. CPU planning and GPU recipe construction; optimization paused. Coarse faceted enclosure avoids known Boolean f32 conversion failures; denser hollow cup tested separately.', 'fixtures': results}
    (OUT / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    return failed


if __name__ == '__main__':
    sys.exit(main())
