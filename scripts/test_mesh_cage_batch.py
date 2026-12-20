"""Atomic frozen indexed-region batches against the release CPU executor."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
import mesh
from mold._legacy.mesh_cage_edit import move_indexed_region, move_indexed_regions
from mold._legacy.mesh_kernel import Client


class CageBatchTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = Path(__file__).resolve().parents[1]
        cls.binary = cls.root / 'target/release/mesh-cli'
        if not cls.binary.is_file():
            raise unittest.SkipTest('existing release CLI required')

    def setUp(self):
        local = self.root / 'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='cage-batch-test-', dir=local)
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)

    def source(self, shared=False):
        vertices = [[0.,0.,0.],[1.,0.,0.],[1.,1.,0.],[0.,1.,0.],
                    [0.,0.,1.],[1.,0.,1.],[1.,1.,1.],[0.,1.,1.]]
        if shared:
            height = mesh.Parameter('height', 1., .5, 2.)
            for point in vertices[4:]:
                point[2] = height.ref(scale=.5, offset=.5)
        faces = [[3,2,1,0],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7],[4,5,6,7]]
        program = mesh.Program().add('cage', mesh.indexed_surface(vertices,faces,
            vertex_groups={'top':[4,5,6,7], 'front':[0,1,4,5]}))
        report = mesh.build(program,binary=self.binary,reference=True,out=self.directory/'source')
        return Path(report['paths']['native'])

    def inspect(self, source):
        with Client(self.binary,reference=True) as client:
            return mesh.ProgramDocument(client).load(source)

    def move(self, source, moves, **options):
        kwargs = dict(step='cage',moves=moves,tolerance=1e-6,binary=self.binary,
                      reference=True,out=self.directory/'edited')
        kwargs.update(options)
        return move_indexed_regions(source,**kwargs)

    @staticmethod
    def top(**changes):
        result = dict(axis='z',count=4,group='top',delta=.25)
        result.update(changes)
        return result

    def test_frozen_selectors_overlap_axes_and_preserve_complete_program(self):
        source = self.source(shared=True)
        original_bytes = source.read_bytes()
        before = self.inspect(source)
        # The second selector must still see z=1 after the first move changes it.
        moves = [self.top(),dict(axis='y',count=2,group='front',where={'z':1.},delta=-.25)]
        # Moving only half a planar side would warp the box: also move its bottom.
        moves.append(dict(axis='y',count=2,group='front',where={'z':0.},to=-.25))
        result = self.move(source,moves,require_convex=True)
        self.assertEqual(source.read_bytes(),original_bytes)
        after = self.inspect(result['paths']['native'])
        expected = deepcopy(before['program'])
        points = expected['steps'][0]['action']['params']['positions']
        for index in [4,5,6,7]:
            points[index][2]['offset'] = .75
        for index in [0,1,4,5]:
            points[index][1] = -.25
        self.assertEqual(after['program'],expected)
        self.assertEqual(after['revision'],before['revision']+1)
        self.assertEqual(after['document_id'],before['document_id'])
        receipt = result
        self.assertEqual(receipt['selected_vertex_count'],6)
        self.assertEqual(receipt['changed_coordinate_count'],8)
        self.assertEqual(receipt['unchanged_coordinate_count'],16)
        self.assertEqual(receipt['total_coordinate_count'],24)
        self.assertEqual([domain['original_local_indices'] for domain in receipt['target_domains']],
                         [[4,5,6,7],[4,5],[0,1]])
        saved = json.loads(Path(result['paths']['receipt']).read_text())
        self.assertEqual(saved,receipt)
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])

    def test_single_move_parity(self):
        source = self.source(shared=True)
        batch = self.move(source,[self.top()])
        single = move_indexed_region(source,step='cage',count=4,axis='z',group='top',delta=.25,
            tolerance=1e-6,binary=self.binary,reference=True,out=self.directory/'single')
        self.assertEqual(self.inspect(batch['paths']['native'])['program'],
                         self.inspect(single['paths']['native'])['program'])
        self.assertNotIn('total_coordinate_count',single)
        self.assertNotIn('unchanged_coordinate_count',single)
        self.assertEqual(Path(batch['paths']['obj']).read_text(),
                         Path(single['paths']['obj']).read_text())

    def test_invalid_batches_are_atomic(self):
        source = self.source()
        original_bytes = source.read_bytes()
        cases = [[], {}, [None], [self.top(extra=True)], [self.top(count=True)],
                 [self.top(axis='xy')], [self.top(group='missing')],
                 [self.top(group=None)], [self.top(where={'q':1.})],
                 [self.top(where={'z':1.0000000000000002})],
                 [self.top(delta=0.)], [self.top(delta=1e-300)],
                 [self.top(to=1.5)], [self.top(delta=None,to=1.)],
                 [self.top(),self.top()],
                 [self.top(),self.top(group=None,where={'x':0.,'z':1.},count=2)],
                 [self.top(),dict(axis='x',count=2,where={'y':0.,'z':0.},delta=0.)]]
        for moves in cases:
            with self.subTest(moves=moves),self.assertRaises(ValueError):
                self.move(source,moves)
            self.assertEqual(source.read_bytes(),original_bytes)
            self.assertFalse((self.directory/'edited').exists())

    def test_source_guard_rejects_after_planning_without_delivery(self):
        source = self.source()
        from mold._legacy import mesh_cage_edit
        real_patch = mesh_cage_edit.patch_source
        def changed_source(*args, **kwargs):
            source.write_bytes(source.read_bytes() + b'\n')
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_cage_edit.patch_source', side_effect=changed_source):
            with self.assertRaisesRegex(ValueError, 'Source changed'):
                self.move(source,[self.top(),dict(axis='y',count=4,group='front',delta=-.25)])
        self.assertFalse((self.directory/'edited').exists())

    def test_late_geometry_failure_rolls_back_whole_batch(self):
        source = self.source()
        original_bytes = source.read_bytes()
        before = self.inspect(source)
        # Final cage collapses the front onto the back after a valid top move.
        with self.assertRaises(ValueError):
            self.move(source,[self.top(),dict(axis='y',count=4,group='front',to=1.)])
        self.assertEqual(source.read_bytes(),original_bytes)
        self.assertFalse((self.directory/'edited').exists())
        self.assertEqual(self.inspect(source),before)


if __name__ == '__main__':
    unittest.main()
