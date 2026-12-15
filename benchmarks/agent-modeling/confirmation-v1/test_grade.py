"""Curator checks. Synthetic analytic fixtures only; never a contestant run."""
import sys
import tempfile
from pathlib import Path
import unittest
import numpy as np
sys.path.insert(0,str(Path(__file__).resolve().parent))
import grade


def obj(path,v,f):
    path.write_text(''.join('v %.12g %.12g %.12g\n'%tuple(p) for p in v)+''.join('f %d %d %d\n'%tuple(t+1) for t in f))


class CuratorTests(unittest.TestCase):
    def test_distance_primitive(self):
        v=np.array([[0,0,0],[1,0,0],[0,1,0]],float); f=np.array([[0,1,2]])
        got=grade.distances(np.array([[.2,.2,1],[2,0,0],[1,1,0],[0,0,0]]),v,f)
        np.testing.assert_allclose(got,[1,1,2**-.5,0],atol=1e-12)

    def test_both_stage_reference_topology_and_revision_is_meaningful(self):
        for case,(_,_,loops,tol,cap) in grade.CASES.items():
            grade.CURRENT_CASE=case
            initial=grade.target(case,'initial'); revised=grade.target(case,'revised')
            for v,f in (initial,revised):
                grade.topology(v,f,loops)
                self.assertLessEqual(len(f),cap)
            self.assertGreater(np.max(np.linalg.norm(initial[0]-revised[0],axis=1)),2*tol)
            # A deleted triangle must fail the required boundary/topology gate.
            _,_,boundary=grade.topology(*initial,loops)
            interior=[i for i,t in enumerate(initial[1]) if not set(t)&set(boundary)]
            remove=interior[len(interior)//2] if interior else 0
            with self.assertRaises(ValueError): grade.topology(initial[0],np.delete(initial[1],remove,axis=0),loops)

    def test_all_case_positive_obj_roundtrips_and_reject_displacement(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'fixture.obj'
            for case in grade.CASES:
                with self.subTest(case=case):
                    v,f=grade.target(case,'initial'); obj(p,v,f)
                    report=grade.grade(case,'initial',p)
                    self.assertTrue(report['passed'])
                    with self.assertRaises(ValueError): grade.grade(case,'revised',p)
                    obj(p,v+[0,0,.10],f)
                    with self.assertRaises(ValueError): grade.grade(case,'initial',p)


if __name__=='__main__': unittest.main()
