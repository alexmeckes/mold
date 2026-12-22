"""Pure planning checks for inspected indexed surfaces."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mold._legacy.mesh_surface_plan import SurfacePlan


class SurfacePlanTests(unittest.TestCase):
    def setUp(self):
        self.parameters = {'height': dict(value=2., min=1., max=4.)}
        height = dict(parameter='height', scale=.25, offset=.5)
        self.params = dict(positions=[[0, 0, 0], [1, 0, 0], [1, 1, height], [0, 1, height]],
                           faces=[[0, 1, 2], [2, 3, 0]], material=7,
                           face_groups={'both': [1, 0], 'first': [0]},
                           vertex_groups={'top': [3, 2], 'both': [1, 2]},
                           coordinate_bound={'parameter': 'height'}, max_rounding_error=1e-7)
        self.plan = SurfacePlan(self.params, self.parameters)

    def test_frozen_intersection_and_binding(self):
        p = self.plan
        self.assertEqual(p.points(face_group='both', count=4),
                         ((0, 0, 0), (1, 0, 0), (1, 1, 1), (0, 1, 1)))
        self.assertIs(p.move('top', count=2, delta={'z': .25})
                      .remember('corner', group='top', face_group='first', where={'z': 1}, count=1)
                      .update('corner', count=1, fn=lambda pt: (pt[0]*2, pt[1], pt[2])), p)
        self.assertEqual(p.points('corner', count=1), ((1, 1, 1),))
        self.assertEqual(p.summary(), dict(vertex_count=4, face_count=2,
            vertex_groups={'top': 2, 'both': 2}, face_groups={'both': 2, 'first': 1},
            added_vertex_groups={'corner': 1}, changed_coordinate_count=3, changed_vertex_count=2))
        expected = deepcopy(self.params)
        expected['vertex_groups']['corner'] = [2]
        expected['positions'][2][0] = 2.
        for i in (2, 3):
            expected['positions'][i][2]['offset'] = .75
        self.assertEqual(p.result(), expected)
        self.assertEqual(self.params['positions'][2][2]['offset'], .5)
        self.assertEqual(self.parameters['height']['value'], 2.)

    def test_fluent_selection_freezes_source_and_chains(self):
        p = self.plan
        where = {'z': 1}
        selection = p.vertices('top', where=where, face_group='first', count=1, remember='tip')
        where['z'] = 0
        self.assertEqual(selection.points(), ((1, 1, 1),))
        self.assertEqual(p.summary()['added_vertex_groups'], {})
        self.assertIs(selection.shift(z=.25).vertices('tip', count=1).set(y=.5)
                      .vertices('top', count=2).map(lambda pt: (pt[0]*2, *pt[1:])), p)
        self.assertEqual(selection.points(), ((1, 1, 1),))
        self.assertEqual(p.result()['vertex_groups']['tip'], [2])
        self.assertEqual(p.result()['positions'][2], [2., .5, dict(
            parameter='height', scale=.25, offset=.75)])
        with self.assertRaisesRegex(ValueError, 'count mismatch'):
            p.vertices('top', count=1)

    def test_intervals_freeze_members_and_read_original_values(self):
        p = self.plan
        bounds = {'x': [0, 1], 'z': (1, 1)}
        top = p.vertices(between=bounds, count=2, remember='rim')
        bounds['x'][1] = 0
        top.shift(z=.25)
        self.assertEqual(top.points(), ((1, 1, 1), (0, 1, 1)))
        p.remember('right', between={'x': (.5, 1), 'z': (1, 1)}, count=1)
        p.move('rim', between={'x': (.5, 1)}, count=1, delta={'x': .5})
        p.update(between={'x': (1, 1), 'z': (1, 1)}, count=1,
                 fn=lambda pt: (pt[0], pt[0] / 2, pt[2]))
        self.assertEqual(p.points('right', count=1), ((1, 1, 1),))
        self.assertEqual(p.result()['vertex_groups']['rim'], [2, 3])
        self.assertEqual(p.result()['positions'][2], [1.5, .5, dict(
            parameter='height', scale=.25, offset=.75)])

    def test_intervals_intersect_all_filters_without_rounding(self):
        near = 1 + 2**-52
        self.params.update(positions=[[1, 1, 0], [near, 1, 0], [1, 0, 0], [1, 1, 1], [1, 1, -1]],
                           faces=[[0, 1, 2], [0, 4, 1]], vertex_groups={'four': [3, 2, 1, 0]})
        p = SurfacePlan(self.params, self.parameters)
        self.assertEqual(p.points('four', face_group='both', where={'y': 1},
                                  between={'x': [0, 1]}, count=1), ((1, 1, 0),))
        self.assertEqual(p.points(between={'x': (near, near)}, count=1), ((near, 1, 0),))
        with self.assertRaisesRegex(ValueError, 'expected 1, found 0'):
            p.points(where={'x': 1}, between={'x': (near, 2)}, count=1)

    def test_interval_validation_and_count_failures_are_atomic(self):
        p = self.plan
        for invalid in ({}, [], 1, {'xy': (0, 1)}, {0: (0, 1)}, {'x': '01'},
                        {'x': (1,)}, {'x': (0, 1, 2)}, {'x': (1, 0)}, {'x': (False, 1)},
                        {'x': (0, float('inf'))}, {'z': (float('nan'), 1)},
                        {'x': (0, 2**53 + 1)}, {'x': (0, 10**400)}):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError) as error:
                p.remember('bad', face_group='both', between=invalid, count=4)
            self.assertNotIn('count mismatch', str(error.exception))
        with self.assertRaisesRegex(ValueError, 'expected 1, found 2') as error:
            p.update(between={'z': (1, 2)}, count=1, fn=lambda _: self.fail())
        self.assertIn('x {1.0: 1, 0.0: 1}', str(error.exception))
        self.assertNotIn('y {', str(error.exception))
        with self.assertRaisesRegex(ValueError, 'no edits'):
            p.result()

    def test_refinements_are_bounded_and_exact(self):
        self.params['positions'] = [[1 + i * 2**-52, i, -i] for i in range(256)]
        p = SurfacePlan(self.params, self.parameters)
        with self.assertRaisesRegex(ValueError, 'expected 1, found 256') as error:
            p.move(between={'x': (1, 2)}, count=1, delta={'x': .5})
        message = str(error.exception)
        self.assertIn('1.0000000000000002: 1', message)
        self.assertIn('...', message)
        self.assertLess(len(message), 512)

    def test_scale_keeps_pivot_and_bindings(self):
        p = self.plan
        self.assertIs(p.vertices('top', count=2).scale(x=1.25, y=1, z=.5,
                                                      origin=(1, 1e20, .5)), p)
        self.assertEqual(p.summary()['changed_coordinate_count'], 3)
        height = dict(parameter='height', scale=.25, offset=.25)
        self.assertEqual(p.result()['positions'][2:], [[1, 1, height], [-.25, 1, height]])
        p.vertices('both', count=2).scale(y=.8)
        self.assertEqual(p.result()['positions'][2][1], .8)

    def test_fluent_failures_leave_no_group_or_partial_writes(self):
        p = self.plan.move('both', count=2, delta={'z': .25})
        expected = p.result()
        top = p.vertices('top', count=2, remember='rim')
        for edit in (lambda: top.set(x=0), lambda: top.shift(y=.5, z=.25),
                     lambda: top.map(lambda pt: (2, 1, 1) if pt[0] else ()),
                     lambda: top.map(lambda pt: top.shift(x=.25)),
                     lambda: p.vertices('top', count=2, remember='top').shift(x=.25)):
            with self.assertRaises(ValueError):
                edit()
            self.assertEqual(p.result(), expected)
        for args in ({}, {'x': True}, {'w': 2}, {'x': 1}, {'x': 1 + 1e-10},
                     {'x': 3}, {'x': 2, 'origin': [0]}, {'x': 2, 'origin': [0, 0, float('inf')]}):
            with self.subTest(args=args), self.assertRaises(ValueError):
                top.scale(**args)
            self.assertEqual(p.result(), expected)
        top.scale(x=2)
        self.assertEqual(p.result()['vertex_groups']['rim'], [2, 3])

    def test_isolated_inputs_and_results(self):
        self.params['positions'].clear()
        self.parameters['height']['value'] = 4.
        p = self.plan.move('top', count=2, to={'y': .5, 'z': 1.5})
        result = p.result()
        self.assertEqual(result['positions'][3][2]['offset'], 1.)
        result['positions'][3][2].clear()
        self.assertEqual(p.result()['positions'][3][2]['offset'], 1.)

    def test_selector_and_group_errors(self):
        p = self.plan
        for options in ({}, {'group': 'missing'}, {'face_group': 'missing'},
                        {'where': {}}, {'where': {'x': True}}, {'where': {'w': 1}},
                        {'where': {'x': 1 + 1e-10}}, {'group': 'both', 'face_group': 'first'}):
            with self.subTest(options=options), self.assertRaises(ValueError):
                p.remember('choice', count=1, **options)
        for count in (True, 0, 16385, 2.0):
            with self.assertRaises(ValueError):
                p.points('top', count=count)
        for name in ('top', 'a-b', '', '1', 'a'*65):
            with self.assertRaises(ValueError):
                p.remember(name, group='top', count=2)
        with self.assertRaises(ValueError):
            p.result()
        p.remember('choice', group='top', count=2)
        with self.assertRaises(ValueError):
            p.remember('choice', group='both', count=2)
        self.assertEqual(p.result()['vertex_groups']['choice'], [2, 3])

    def test_group_capacity_and_absent_vertex_groups(self):
        del self.params['vertex_groups']
        p = SurfacePlan(self.params, self.parameters)
        self.assertEqual(p.remember('rim', face_group='first', count=3)
                         .result()['vertex_groups'], {'rim': [0, 1, 2]})
        self.params['vertex_groups'] = {f'g{i}': [0] for i in range(64)}
        p = SurfacePlan(self.params, self.parameters)
        with self.assertRaisesRegex(ValueError, '64 groups'):
            p.remember('rim', face_group='first', count=3)
        self.assertEqual(p.summary()['added_vertex_groups'], {})

    def test_atomic_write_conflicts_and_invalid_moves(self):
        p = self.plan.move('top', count=2, to={'z': 0})
        expected = p.result()
        for args in ({}, {'to': {}, 'delta': {'x': 1}}, {'delta': {}},
                     {'to': {'x': 1}}, {'delta': {'x': .5, 'z': 1}},
                     {'delta': {'x': 1e-10}}, {'to': {'x': 2.1}}, {'to': {'x': 1e-50}},
                     {'delta': {'xx': 1}}, {'delta': {'x': True}}, {'to': {'x': float('nan')}}):
            with self.subTest(args=args), self.assertRaises(ValueError):
                p.move('both', count=2, **args)
            self.assertEqual(p.result(), expected)
        p.move('both', count=2, delta={'x': -.25, 'y': .25})
        self.assertEqual(p.result()['positions'][2], [.75, 1.25, dict(
            parameter='height', scale=.25, offset=-.5)])

    def test_callback_failures_allow_retry(self):
        p = self.plan
        def fail(pt):
            if pt[0] == 0:
                raise RuntimeError('late failure')
            return (2, 1, 1)
        with self.assertRaises(RuntimeError):
            p.update('top', count=2, fn=fail)
        for fn in (None, lambda pt: pt, lambda pt: (1, 2), lambda pt: (0, False, 1),
                   lambda pt: p.remember('new', count=2, group='top')):
            with self.assertRaises(ValueError):
                p.update('top', count=2, fn=fn)
        with self.assertRaises(ValueError):
            p.result()
        p.update('top', count=2, fn=lambda pt: [pt[0]*2, *pt[1:]])
        self.assertEqual(p.summary()['changed_coordinate_count'], 1)

    def test_rounding_and_inexact_offset(self):
        self.params['max_rounding_error'] = 0
        p = SurfacePlan(self.params, self.parameters)
        with self.assertRaisesRegex(ValueError, 'precision'):
            p.move('top', count=2, to={'y': .1})
        with self.assertRaisesRegex(ValueError, 'offset'):
            p.move('top', count=2, to={'z': 2.**-60})


if __name__ == '__main__':
    unittest.main()
