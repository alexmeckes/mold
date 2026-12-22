"""Independent rectangular-section drawing, native edit and rollback regressions."""
import copy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
import mesh
from mold._legacy.mesh_kernel import Client, KernelError

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT / 'target/release/mesh-cli')).resolve()


def cargo_drawing(axis='Y'):
    # Authored from the c01 prose table, without reference geometry or target code.
    return dict(kind='rectangular_sections', axis=axis,
                sections=[dict(station=-.80, min=[-.24,.14], max=[.24,.36]),
                          dict(station=-.30, min=[{'parameter':'left'},.04], max=[.42,.52]),
                          dict(station=.35, min=[-.34,.08], max=[.34,.46]),
                          dict(station=.75, min=[-.16,.18], max=[.16,.30])],
                dimensions={'left':-.42}, tolerance=.004, volume_tolerance=.004,
                max_triangles=4000)


def bounds():
    return {'left': dict(min=-.50, max=-.40)}


def vertices(path):
    return {tuple(map(float,line.split()[1:])) for line in Path(path).read_text().splitlines()
            if line.startswith('v ')}


class RectangularSectionsDrawingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BINARY.is_file():
            raise unittest.SkipTest('existing release binary required')

    def setUp(self):
        (ROOT / 'artifacts/local').mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local', prefix='rectangular-sections-test-')
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.options = dict(binary=BINARY, reference=True)

    def build(self, spec=None, name='built'):
        return mesh.build_drawing(cargo_drawing() if spec is None else spec,
                                  parameter_bounds=bounds(), out=self.path/name, **self.options)

    def edit(self, source, **updates):
        options = dict(name='left', expected=-.42, value=-.50, out=self.path/'edited')
        options.update(updates)
        return mesh.edit_dimension(source, **options, **self.options)

    def test_fresh_dimension_edit_preserves_identity_source_and_locality(self):
        built = self.build()
        source = Path(built['paths']['native']); before = source.read_bytes()
        edited = self.edit(source)
        self.assertEqual(edited['document_id'], built['document_id'])
        self.assertEqual(edited['revision'], built['revision'] + 1)
        self.assertTrue(edited['verification']['submitted_export_from_second_fresh_process'])
        self.assertEqual(source.read_bytes(), before)
        original = json.loads(before)['payload']['content']['program']['definition']
        revised = json.loads(Path(edited['paths']['native']).read_text())['payload']['content']['program']['definition']
        expected = copy.deepcopy(original); expected['parameters']['left']['value'] = -.50
        self.assertEqual(revised, expected)
        target = copy.deepcopy(cargo_drawing()); target['dimensions']['left'] = -.50
        self.assertEqual(edited['verification']['dimension_target']['target'], target)
        for delivery in (built, edited):
            contacts = delivery['export_checks']['self_intersections']
            self.assertEqual(contacts, mesh.check_self_intersections(delivery['paths']['obj']))
            self.assertTrue(contacts['ok'])
            self.assertEqual(contacts['issue_count'], 0)
            receipt = mesh.check_delivery_receipt(delivery['paths']['receipt'])
            recorded = {check['name']: check for check in receipt['recorded_checks']['exports']}
            self.assertEqual(recorded['self_intersections']['scope'], 'exported_obj_triangles')
        old = vertices(built['paths']['obj']); new = vertices(edited['paths']['obj'])
        # Exactly the two declared section corners move; all other source positions persist.
        removed, added = old-new, new-old
        self.assertEqual(len(removed), 2); self.assertEqual(len(added), 2)
        for point in removed:
            self.assertAlmostEqual(point[0], -.42, places=6)
            self.assertAlmostEqual(point[1], -.30, places=6)
        for point in added:
            self.assertAlmostEqual(point[0], -.50, places=6)
            self.assertAlmostEqual(point[1], -.30, places=6)
        self.assertEqual({p[2] for p in removed}, {p[2] for p in added})

    def test_axis_variations_retain_world_station_and_ordered_remaining_axes(self):
        for axis in 'XYZ':
            with self.subTest(axis=axis):
                built = self.build(cargo_drawing(axis), name='axis-'+axis)
                points = vertices(built['paths']['obj']); index = 'XYZ'.index(axis)
                self.assertAlmostEqual(min(p[index] for p in points), -.80, places=6)
                self.assertAlmostEqual(max(p[index] for p in points), .75, places=6)
                uv = [i for i in range(3) if i != index]
                for station,lo,hi in [(-.80,[-.24,.14],[.24,.36]),(-.30,[-.42,.04],[.42,.52]),
                                      (.35,[-.34,.08],[.34,.46]),(.75,[-.16,.18],[.16,.30])]:
                    section = [p for p in points if abs(p[index]-station)<1e-6]
                    self.assertEqual(len(section),4)
                    for n in range(2):
                        self.assertAlmostEqual(min(p[uv[n]] for p in section),lo[n],places=6)
                        self.assertAlmostEqual(max(p[uv[n]] for p in section),hi[n],places=6)
                self.assertEqual(built['verification']['obj_topology']['topology']['euler_characteristic'],2)

    def test_affine_binding_survives_build_and_dimension_edit(self):
        spec = cargo_drawing()
        spec['sections'][1]['min'][0] = {'parameter':'left','scale':2.,'offset':.42}
        built = self.build(spec)
        edited = self.edit(built['paths']['native'], value=-.46)
        program = json.loads(Path(edited['paths']['native']).read_text())['payload']['content']['program']['definition']
        def references(value):
            if isinstance(value,dict):
                if 'parameter' in value: yield value
                for item in value.values(): yield from references(item)
            elif isinstance(value,list):
                for item in value: yield from references(item)
        self.assertEqual(list(references(program)),[{'parameter':'left','scale':2.,'offset':.42}]*2)
        self.assertEqual(edited['verification']['dimension_target']['target']['sections'],spec['sections'])
        self.assertAlmostEqual(min(p[0] for p in vertices(edited['paths']['obj'])),-.50,places=6)

    def test_invalid_schema_and_degenerate_sections_reject_without_output(self):
        original = cargo_drawing()
        mutations = [lambda s:s.update(axis='y'), lambda s:s.update(unexpected=0),
                     lambda s:s.update(sections=s['sections'][:1]),
                     lambda s:s['sections'][1].update(station=-.80),
                     lambda s:s['sections'].reverse(),
                     lambda s:s['sections'][2].update(min=[.34,.08]),
                     lambda s:s['sections'][2].update(max=[-.35,.46]),
                     lambda s:s['sections'][2].update(station=float('nan')),
                     lambda s:s['sections'][2].update(min=[0]),
                     lambda s:s['sections'][2].update(extra=0)]
        for i, mutate in enumerate(mutations):
            spec = copy.deepcopy(original); mutate(spec)
            out = self.path/str(i)
            with self.subTest(i=i), self.assertRaises(ValueError):
                mesh.build_drawing(spec,parameter_bounds=bounds(),out=out,**self.options)
            self.assertFalse(out.exists())

    def test_guard_out_of_bounds_and_stale_target_roll_back(self):
        built=self.build(); source=Path(built['paths']['native']); before=source.read_bytes()
        for i,updates in enumerate([dict(expected=-.41),dict(value=-.42),dict(value=-.51),dict(name='absent')]):
            out=self.path/f'bad-{i}'
            with self.subTest(updates=updates), self.assertRaises((ValueError,KernelError)):
                self.edit(source,out=out,**updates)
            self.assertFalse(out.exists()); self.assertEqual(source.read_bytes(),before)
        with Client(BINARY,reference=True) as client:
            doc=mesh.ProgramDocument(client); doc.load(source); doc.set_parameters(left=-.45)
            stale=self.path/'stale.json'; doc.save(stale)
        out=self.path/'stale-edit'
        with self.assertRaises(ValueError): self.edit(stale,out=out)
        self.assertFalse(out.exists()); self.assertEqual(source.read_bytes(),before)


if __name__ == '__main__':
    unittest.main()
