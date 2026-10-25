import math
import unittest

from authored_path_oracles import expanded_graph_witness, fillet_samples, inspect_quad_mesh, match_positions, segment_distance, signed_turns


class AuthoredPathOracleTests(unittest.TestCase):
    def test_fillet_tangency_radius_and_equal_angles(self):
        result = fillet_samples([0, 0], [2, 0], [2, 2], .5, 4)
        self.assertEqual(result['center'], [1.5, .5])
        self.assertAlmostEqual(result['sweep_radians'], math.pi/2)
        match_positions(result['samples'], [[1.5, 0], [2, .5]], 1e-12)
        for point in result['samples']:
            self.assertAlmostEqual(math.dist(point, result['center']), .5)
        with self.assertRaises(AssertionError):
            match_positions(result['samples'], [[1.5, -.1]])

    def test_concavity_requires_both_turn_signs(self):
        concave = signed_turns([[0, 0], [3, 0], [3, 1], [1, 1], [1, 3], [0, 3]])
        self.assertGreater(max(concave), 0)
        self.assertLess(min(concave), 0)
        convex = signed_turns([[0, 0], [3, 0], [3, 3], [0, 3]])
        self.assertGreater(min(convex), 0)

    def test_edge_distance_uses_segment_extent(self):
        self.assertEqual(segment_distance([.5, 1], [0, 0], [1, 0]), 1)
        self.assertAlmostEqual(segment_distance([2, 1], [0, 0], [1, 0]), 2**.5)

    def test_exact_witness_matching_rejects_duplicates_and_extra_samples(self):
        with self.assertRaises(AssertionError):
            match_positions([[0, 0], [0, 0]], [[0, 0], [1, 0]], exact=True)
        with self.assertRaises(AssertionError):
            match_positions([[0, 0], [1, 0]], [[0, 0]], exact=True)

    def graph_fixture(self):
        params = dict(nodes=[dict(position=[0, 0, 0], radius=0, depth=1),
                             dict(position=[2, 0, 0], radius=0, depth=3)],
                      section=dict(depth=1), paths=[dict(nodes=[0, 1], closed=False)], turn_segments=2)
        mesh = dict(vertices={'1':[0, 0, 1], '2':[2, 0, 7], '3':[1, 0, 3]},
                    edges={'4':dict(vertices=[1, 3]), '5':dict(vertices=[3, 2])})
        lift = lambda point,depth: [point[0], point[1], point[0]**2+depth]
        return mesh, params, lift

    def test_graph_midpoint_samples_source_before_depth_displacement(self):
        mesh,params,lift = self.graph_fixture()
        report = expanded_graph_witness(mesh, params, ['1', '2'], ['4', '5'], lift)
        self.assertEqual(report['independently_lifted_midpoints'], 1)
        # Averaging the final endpoint positions produces z=4; source sampling
        # at x=1 followed by averaged authored depth produces the correct z=3.
        mesh['vertices']['3'][2] = 4
        with self.assertRaises(AssertionError):
            expanded_graph_witness(mesh, params, ['1', '2'], ['4', '5'], lift)

    def test_graph_rejects_missing_and_swapped_centerline_edges(self):
        mesh,params,lift = self.graph_fixture()
        with self.assertRaises(AssertionError):
            expanded_graph_witness(mesh, params, ['1', '2'], ['4'], lift)
        mesh['edges']['5']['vertices'] = [1, 2]
        with self.assertRaises(AssertionError):
            expanded_graph_witness(mesh, params, ['1', '2'], ['4', '5'], lift)

    def test_closed_volume_has_no_unrelated_fixture_size_cap(self):
        points = [[0,0,0],[4,0,0],[4,4,0],[0,4,0],[0,0,2],[4,0,2],[4,4,2],[0,4,2]]
        faces = [[1,4,3,2],[5,6,7,8],[1,2,6,5],[2,3,7,6],[3,4,8,7],[4,1,5,8]]
        pairs = sorted({tuple(sorted(pair)) for face in faces for pair in zip(face,face[1:]+face[:1])})
        mesh = dict(vertices={str(i+1):point for i,point in enumerate(points)},
                    faces={str(i+9):dict(vertices=face) for i,face in enumerate(faces)},
                    edges={str(i+15):dict(vertices=list(pair)) for i,pair in enumerate(pairs)})
        self.assertAlmostEqual(inspect_quad_mesh(mesh,True)['signed_volume'],32)
        for face in mesh['faces'].values():
            face['vertices'].reverse()
        with self.assertRaises(AssertionError):
            inspect_quad_mesh(mesh,True)


if __name__ == '__main__':
    unittest.main()
