"""Independent checks for the composition evidence grader (no CLI/build needed)."""
import copy
import unittest

from verify_core_primitive_composition import audit, check_final


def tetrahedron():
    points = {'1': [0.,0.,0.], '2': [1.,0.,0.], '3': [0.,1.,0.], '4': [0.,0.,1.]}
    loops = [[1,3,2], [1,2,4], [2,3,4], [3,1,4]]
    pairs = sorted({tuple(sorted((a,b))) for face in loops for a,b in zip(face,face[1:]+face[:1])})
    return dict(vertices=points, edges={str(i):dict(vertices=p) for i,p in enumerate(pairs)},
                faces={str(i):dict(vertices=face,corner_uvs=[[0.,0.]]*3,material=3) for i,face in enumerate(loops)})


class EvidenceGrader(unittest.TestCase):
    def test_oriented_volume_and_incidence(self):
        report = audit(tetrahedron(), True)
        self.assertEqual(report['counts'], [4,6,4])
        self.assertEqual(report['boundary_edges'], 0)
        self.assertAlmostEqual(report['signed_volume'], 1/6)

    def test_reversed_face_rejects(self):
        mesh = tetrahedron()
        mesh['faces']['0']['vertices'].reverse()
        with self.assertRaises(AssertionError):
            audit(mesh)

    def test_holed_polygon_is_outside_grader_domain(self):
        mesh = tetrahedron()
        mesh['faces']['0']['hole_starts'] = [2]
        with self.assertRaises(AssertionError):
            audit(mesh)

    def test_missing_edge_rejects(self):
        mesh = tetrahedron()
        mesh['edges'].pop('0')
        with self.assertRaises(AssertionError):
            audit(mesh)

    def test_incomplete_optional_channel_rejects(self):
        mesh = tetrahedron()
        mesh['game_attributes'] = {'colors': {'0': [[.25,.5,.75,1.]]*3}}
        with self.assertRaises(AssertionError):
            check_final(mesh, dict(counts=[4,6,4],closed=True,channels=['colors']))

    def test_attribute_owner_rejects(self):
        mesh = copy.deepcopy(tetrahedron())
        mesh['game_attributes'] = {'uv1': {'missing': [[0.,0.]]*3}}
        with self.assertRaises(AssertionError):
            audit(mesh)


class RejectionReporting(unittest.TestCase):
    def test_original_rejection_keeps_acceptance_incomplete(self):
        from verify_core_primitive_composition import rejected_original
        response = dict(revision=0, error='bevel rejected', diagnostic=dict(
            step='bevel', code='program_failed', cause=dict(code='unsupported_operation',
            condition='bevel neighborhood contains protected seam/crease edges')))
        report = rejected_original(response, dict(vertices={}, edges={}, faces={}))
        self.assertEqual(report['status'], 'rejected')
        self.assertFalse(report['acceptance_complete'])
        with self.assertRaises(AssertionError):
            rejected_original(response, tetrahedron())


if __name__ == '__main__':
    unittest.main()
