import unittest

import numpy as np
from grader import check_hole


def ring(n, radius=3):
    angles = .22 + np.arange(n)*2*np.pi/n
    return radius*np.c_[np.cos(angles), np.sin(angles)]


class ApertureTests(unittest.TestCase):
    def test_rounded_split_is_still_one_facet(self):
        p = ring(32)
        split = np.insert(p, 1, (p[0] + 2*p[1])/3, axis=0)
        check_hole(split.round(3), [0,0])

    def test_split_cannot_supply_sixteenth_facet(self):
        p = ring(15)
        with self.assertRaises(ValueError):
            check_hole(np.insert(p, 1, (p[0] + p[1])/2, axis=0).round(3), [0,0])

    def test_wrong_diameter(self):
        with self.assertRaises(ValueError):
            check_hole(ring(32, 3.15), [0,0])

    def test_shifted_hole(self):
        with self.assertRaises(ValueError):
            check_hole(ring(32) + [.22,0], [0,0])
