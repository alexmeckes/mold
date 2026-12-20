"""Literal corner edits against actual saved native prisms (CPU reference)."""
from copy import deepcopy
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
import mesh
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_prism_edit import edit_prism_corner
from mold._legacy.mesh_source_edit import patch_source


class PrismEditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = Path(__file__).resolve().parents[1]
        cls.binary = cls.root / 'target/release/mesh-cli'
        if not cls.binary.is_file():
            raise unittest.SkipTest('existing release CLI required')

    def setUp(self):
        local = self.root / 'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='prism-edit-test-', dir=local)
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)

    def source(self, *, spec=None, program=None):
        spec = spec or dict(kind='simple_prism', outline=[[0., -0.], [2., 0.], [2., 1.], [0., 1.]],
                            height={'parameter':'h'}, dimensions={'h':1.}, plane='xz', origin=[0., 3., 0.],
                            tolerance=1e-6, volume_tolerance=1e-5, max_triangles=100)
        if program is None:
            program = mesh.compile_drawing(spec, parameter_bounds={
                name:dict(min=.5, max=2.) for name in spec.get('dimensions', {})})
        result = mesh.build(program, binary=self.binary, out=self.directory/'source',
                            reference=True, verify=True, dimension_policy=spec)
        return Path(result['paths']['native'])

    def edit(self, source, **kwargs):
        return edit_prism_corner(source, index=0, expected=[0., -0.], value=[-.25, -.125],
                                 binary=self.binary, reference=True, out=self.directory/'edited', **kwargs)

    def test_full_history_identity_references_and_target(self):
        source = self.source()
        immutable = source.read_bytes()
        with Client(self.binary, reference=True) as c:
            doc = mesh.ProgramDocument(c)
            before = doc.load(source)
        result = self.edit(source)
        self.assertEqual(source.read_bytes(), immutable)
        self.assertEqual(result['changed_field_count'], 1)
        self.assertEqual(result['history_policy'], 'full')
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
        self.assertTrue(result['export_checks']['panels']['ok'])
        with Client(self.binary, reference=True) as c:
            after = mesh.ProgramDocument(c).load(result['paths']['native'])
            self.assertEqual(after['document_id'], before['document_id'])
            self.assertEqual(after['revision'], before['revision']+1)
            expected_program = deepcopy(before['program'])
            expected_program['steps'][0]['action']['outer']['points'][0] = [-.25, -.125]
            self.assertEqual(after['program'], expected_program)
            target = c.call({'command':'read_dimension_target'})['target']
            self.assertEqual(target['outline'][0], [-.25, -.125])
            self.assertEqual(target['height'], {'parameter':'h'})
            c.call({'command':'undo', 'expected_revision':after['revision']})
            restored = c.inspect()
            self.assertEqual(restored['program'], before['program'])

    def test_argument_mismatch_noop_bound_and_invalid_polygon_are_atomic(self):
        source = self.source()
        immutable = source.read_bytes()
        cases = [dict(index=True), dict(index=1.0), dict(index=-1), dict(index=64),
                 dict(expected=[0., 0.]), dict(expected=[1., -0.]),
                 dict(value=[0., -0.]), dict(value=[0., 0.]), dict(value=[float('nan'),0]),
                 dict(value=[float('inf'),0]), dict(value=[2**53+1,0]),
                 dict(value=[{'parameter':'h'},0]), dict(value=[2.,1.])]
        for case in cases:
            arguments = dict(index=0, expected=[0.,-0.], value=[-.25,-.125])
            arguments.update(case)
            with self.subTest(case=case), self.assertRaises(ValueError):
                edit_prism_corner(source, binary=self.binary, reference=True,
                                  out=self.directory/'rejected', **arguments)
            self.assertFalse((self.directory/'rejected').exists())
            self.assertEqual(source.read_bytes(), immutable)

    def test_same_bounds_unrelated_polygon_rejected(self):
        spec = dict(kind='simple_prism', outline=[[0.,0.],[2.,0.],[2.,2.],[0.,2.]], height=1.,
                    tolerance=1e-6, volume_tolerance=1e-5, max_triangles=100)
        program = mesh.extrude(mesh.Polygon([[0.,0.],[2.,0.],[2.,2.],[1.,1.],[0.,2.]]),1.)
        # Save an intentionally unrelated target without using a checked delivery.
        source = self.directory/'unrelated.json'
        with Client(self.binary, reference=True) as c:
            d = mesh.ProgramDocument(c); d.build(program)
            snapshot = d.inspect()
            c.call(dict(command='save_with_dimension_target', path=str(source),
                        expected_revision=snapshot['revision'], target=spec))
        with self.assertRaises(ValueError):
            edit_prism_corner(source,index=0,expected=[0.,0.],value=[-.25,-.125],
                              binary=self.binary,reference=True,out=self.directory/'edited')
        self.assertFalse((self.directory/'edited').exists())

    def test_bound_corner_rejected(self):
        spec = dict(kind='simple_prism', outline=[[{'parameter':'x'},0.],[2.,0.],[2.,1.],[0.,1.]],
                    dimensions={'x':0.},height=1.,tolerance=1e-6,volume_tolerance=1e-5,max_triangles=100)
        program = mesh.compile_drawing(spec, parameter_bounds={'x':dict(min=-.2,max=.2)})
        source = self.source(spec=spec, program=program)
        with self.assertRaises(ValueError):
            edit_prism_corner(source,index=0,expected=[0.,0.],value=[-.25,-.125],
                              binary=self.binary,reference=True,out=self.directory/'edited')
        self.assertFalse((self.directory/'edited').exists())

    def test_stale_saved_target_is_rejected(self):
        source = self.source()
        stale = self.directory/'stale.json'
        with Client(self.binary, reference=True) as c:
            d = mesh.ProgramDocument(c); d.load(source)
            d.set_parameters(h=1.25)
            d.save(stale)
        with self.assertRaisesRegex(ValueError, 'stale'):
            self.edit(stale)
        self.assertFalse((self.directory/'edited').exists())

    def test_original_base_geometry_is_audited(self):
        # This standard four-step program is retained over extra original geometry.
        # Program correspondence alone cannot detect that immutable base mesh.
        spec = dict(kind='simple_prism', outline=[[1.,1.],[2.,1.],[2.,2.],[1.,2.]], height=1.,
                    tolerance=1e-6, volume_tolerance=1e-5, max_triangles=100)
        source = self.directory/'extra-base.json'
        with Client(self.binary, reference=True) as c:
            c.apply([{'command':'operation', 'operation':{'kind':'primitive',
                     'parameters':{'kind':'box', 'size':[.2,.2,.2]}}}])
            d = mesh.ProgramDocument(c)
            d.build(mesh.extrude(mesh.Polygon(spec['outline']),1.))
            snapshot = d.inspect()
            c.call(dict(command='save_with_dimension_target', path=str(source),
                        expected_revision=snapshot['revision'], target=spec))
        with self.assertRaisesRegex(ValueError, 'Measurement'):
            edit_prism_corner(source,index=0,expected=[1.,1.],value=[.75,.875],
                              binary=self.binary,reference=True,out=self.directory/'edited')
        self.assertFalse((self.directory/'edited').exists())

    def test_source_audit_hash_is_enforced(self):
        source = self.source()
        with self.assertRaisesRegex(ValueError, 'Source changed'):
            patch_source(source, [], binary=self.binary, reference=True,
                         out=self.directory/'rejected', expected_source_sha256='0'*64)
        self.assertFalse((self.directory/'rejected').exists())
        from mold._legacy import mesh_prism_edit
        real_patch = mesh_prism_edit.patch_source
        def raced(*args, **kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_prism_edit.patch_source', side_effect=raced):
            with self.assertRaisesRegex(ValueError, 'Source changed'):
                self.edit(source)
        self.assertFalse((self.directory/'edited').exists())


if __name__ == '__main__':
    unittest.main()
