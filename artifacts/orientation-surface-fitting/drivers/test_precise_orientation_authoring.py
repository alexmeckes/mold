#!/usr/bin/env python3
"""Exact preservation checks for the orientation-only experiment."""
import copy
import unittest
from check import ROOT
from verify_full_profile_junctions import read
from prepare_precise_orientation import prepare
from prepare_precise_reconstruction import resolved_operation, named_commands


class OrientationAuthoring(unittest.TestCase):
    def test_only_mode_changes_for_both_frozen_fixtures(self):
        for fixture in ('original','y'):
            with self.subTest(fixture=fixture):
                folder = ROOT/'artifacts/reference-guided-reconstruction'/fixture
                config = read(folder/'operations.json.gz')
                original = resolved_operation(config['operation'])
                source, operation, proof = prepare(fixture)
                restored = copy.deepcopy(operation)
                self.assertEqual(restored['params'].pop('frame_mode'), 'orientation')
                self.assertEqual(restored, original)
                self.assertEqual(source, read(folder/'source.mesh.json.gz'))
                stages = named_commands(source, operation)
                self.assertEqual(stages[-1][0]['operation']['params']['frame_mode'], 'orientation')
                self.assertEqual(stages[-1][0]['operation']['params']['constraints']['solver'], original['params']['constraints']['solver'])
                self.assertEqual(proof['frozen_gate_samples'], 2890 if fixture == 'original' else 1156)


if __name__ == '__main__':
    unittest.main()
