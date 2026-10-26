#!/usr/bin/env python3
"""Focused tests for conservative CC1 support/impossibility witnesses."""
import copy
import unittest
from diagnose_precise_y_finishing import source_support, expected_children, validate_child_connectivity, fixed_support


def cage():
    faces = {'10':dict(vertices=[1,2,5,4]), '11':dict(vertices=[2,3,6,5]),
             '12':dict(vertices=[4,5,8,7]), '13':dict(vertices=[5,6,9,8])}
    pairs=sorted({tuple(sorted((q[i],q[(i+1)%4]))) for f in faces.values() for q in [f['vertices']] for i in range(4)})
    return dict(vertices={str(i):[float((i-1)%3),float((i-1)//3),0.] for i in range(1,10)},
                faces=faces, edges={str(14+i):dict(vertices=list(pair),crease=0.) for i,pair in enumerate(pairs)},next_id=26)


def edge_point(source,pair):
    pairs=sorted(tuple(sorted(e['vertices'])) for e in source['edges'].values())
    return str(source['next_id']+len(source['faces'])+pairs.index(pair))


class SupportTests(unittest.TestCase):
    def test_smooth_masks_include_remote_neighbors(self):
        source=cage();masks=source_support(source)
        self.assertEqual(masks['5'],set(map(str,range(1,10))))
        ep=edge_point(source,(2,5))
        self.assertEqual(masks[ep],{'1','2','3','4','5','6'})
        # The mutable source vertex need not itself occur in the child triangle.
        self.assertFalse(fixed_support([ep,'26','5'],masks,set(source['vertices'])-{'1'}))
        self.assertTrue(fixed_support([ep,'26','5'],masks,set(source['vertices'])))

    def test_boundary_and_binary_crease_masks(self):
        source=cage();masks=source_support(source)
        self.assertEqual(masks['2'],{'1','2','3'})
        self.assertEqual(masks[edge_point(source,(1,2))],{'1','2'})
        for e in source['edges'].values():
            if tuple(e['vertices']) in ((2,5),(5,8)):
                e['crease']=1.
        masks=source_support(source)
        self.assertEqual(masks[edge_point(source,(2,5))],{'2','5'})
        self.assertEqual(masks['5'],{'2','5','8'})
        self.assertEqual(masks['2'],{'2'}) # Three hard neighbors hold the corner.
        self.assertTrue(fixed_support(['5'],masks,{'2','5','8'}))
        self.assertFalse(fixed_support(['5'],masks,{'5','8'}))

    def test_exact_child_connectivity_and_parent_attribution(self):
        source=cage();children=expected_children(source)
        self.assertEqual(children[('1','30','26','31')],dict(source_face='10',source_corner=0))
        actual=dict(faces={str(100+i):dict(vertices=list(map(int,q))) for i,q in enumerate(children)})
        attribution=validate_child_connectivity(source,actual)
        self.assertEqual(len(attribution),16)
        self.assertEqual(attribution['100'],dict(source_face='10',source_corner=0))
        corrupt=copy.deepcopy(actual)
        corrupt['faces']['100']['vertices'][1]=32
        with self.assertRaises(AssertionError):validate_child_connectivity(source,corrupt)
        duplicate=copy.deepcopy(actual)
        duplicate['faces']['101']=copy.deepcopy(duplicate['faces']['100'])
        with self.assertRaises(AssertionError):validate_child_connectivity(source,duplicate)


if __name__=='__main__': unittest.main()
