#!/usr/bin/env python3
"""Protect source-domain authorization and independent target authoring."""
import copy
import unittest
from check import ROOT
from verify_full_profile_junctions import read
from prepare_precise_influence import barycentric_xy
from prepare_precise_reconstruction import author_y, audit_reconstruction, named_commands, typed_operation, resolved_operation


class ReconstructionAuthoring(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        base = ROOT/'artifacts/precise-junction-finishing/independent-y'
        cls.native = read(base/'source/candidate.precise.native.json.gz')
        cls.cc1 = read(base/'diagnostic-control/unmodified-source-cc1.mesh.json.gz')

    def test_preserves_source_and_explicit_mouth_pins(self):
        before = copy.deepcopy(self.native)
        source, operation, report = author_y(self.native, self.cc1)
        self.assertEqual(before, self.native)
        self.assertEqual((report['faces'], report['vertices'], report['pins']), (256, 273, 32))
        outputs = self.native['payload']['initial']['outputs']
        mouths = {e['id'] for i in range(3) for e in outputs[f'junction.vertices.incoming_section_{i}']['entities']}
        self.assertTrue(mouths <= set(operation['pins']))
        self.assertEqual(source, before['payload']['initial']['mesh'])

    def test_witness_barycentrics_reject_outside_without_clamping(self):
        triangle = [[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]]
        self.assertIsNone(barycentric_xy(triangle,-1e-12,.5))
        self.assertIsNotNone(barycentric_xy(triangle,.25,.25))

    def test_direct_operation_uses_typed_adjacent_envelope(self):
        _, operation, _ = author_y(self.native, self.cc1)
        typed = typed_operation(operation)
        self.assertEqual(set(typed), {'kind','parameters'})
        self.assertEqual(typed['kind'], 'subdivision_surface_fit')
        self.assertEqual(resolved_operation(typed), operation)

    def test_publication_dependencies_use_count_checked_names(self):
        source, operation, _ = author_y(self.native, self.cc1)
        stages = named_commands(source, operation)
        self.assertEqual(sum(map(len, stages[:-1])), 258)
        self.assertTrue(all(len(stage) <= 256 for stage in stages))
        edit = stages[-1][0]
        self.assertEqual(edit['target']['min_count'], 256)
        for constraint in edit['operation']['params']['constraints']['positions']:
            self.assertIsInstance(constraint['sample']['face'], str)
        def walk(value):
            if isinstance(value, dict):
                self.assertNotIn('entities', value)
                if 'entity_kind' in value:
                    self.assertEqual(value['min_count'], value['max_count'])
                if value.get('kind') == 'vertex_bounds':
                    self.assertNotIn('mode', value)
                for child in value.values(): walk(child)
            elif isinstance(value, list):
                for child in value: walk(child)
        walk(stages)

    def test_fixed_control_mutation_rejected(self):
        source, operation, _ = author_y(self.native, self.cc1)
        result = copy.deepcopy(source)
        audit_reconstruction(source, result, operation)
        pin = str(operation['pins'][0])
        result['vertices'][pin][2] += 1e-12
        with self.assertRaises(AssertionError):
            audit_reconstruction(source, result, operation)

    def test_complete_quad_quadrature_and_frame_centers(self):
        _, operation, _ = author_y(self.native, self.cc1)
        constraints = operation['params']['constraints']
        positions = constraints['positions']
        self.assertEqual({p['sample']['face'] for p in positions}, set(operation['faces']))
        self.assertEqual(len(positions), 256)
        targets = {p['sample']['face']: p['target'] for p in positions}
        self.assertEqual(len(constraints['frames']), 64)
        for f in constraints['frames']:
            self.assertEqual(f['center'], targets[f['sample']['face']])
            self.assertAlmostEqual(sum(x*x for x in f['normal']), 1.)
            self.assertAlmostEqual(sum(x*x for x in f['tangent']), 1.)
            self.assertAlmostEqual(sum(a*b for a,b in zip(f['normal'],f['tangent'])), 0.)


if __name__ == '__main__': unittest.main()
