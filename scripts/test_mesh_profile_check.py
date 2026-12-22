"""CPU-only exact rectangular-profile coverage regressions."""
from pathlib import Path
import sys
import tempfile
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
sys.path.insert(0, str(Path(__file__).resolve().parent / "oracles"))
from python_export_checks.mesh_profile_check import _coverage
from mold._legacy.mesh_profile_check import profile_boxes, check_extruded_profile
from mold._legacy.mesh_box_check import _expected, _grid_cage
from mold._legacy.mesh_export_checks import check_export

OUTER = {'min': [0,0], 'max': [4,4]}
HOLES = [{'min': [1,1], 'max': [3,3]}]


class ProfileTests(unittest.TestCase):
    def write(self, path, vertices, faces):
        path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in vertices)+
                        ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in faces))

    def test_axes_and_export_integration(self):
        for axis in 'XYZ':
            boxes = profile_boxes(OUTER, HOLES, axis=axis, interval=[-1,2])
            rectangles,_ = _expected(boxes)
            vertices,quads = _grid_cage(rectangles)
            triangles = [t for a,b,c,d in quads for t in [(a,b,c),(a,c,d)]]
            with tempfile.TemporaryDirectory() as directory:
                path = Path(directory)/'mesh.obj'
                self.write(path, vertices, triangles)
                options = dict(outer=OUTER,holes=HOLES,axis=axis,interval=[-1,2],tolerance=0)
                report = check_export(path, {'extruded_profile':options},mesh=None,scale=None)
                self.assertTrue(report['extruded_profile']['coverage']['ok'])

    def test_void_crossing_correct_vertices_and_count(self):
        boxes = profile_boxes(OUTER, HOLES, axis='Z', interval=[0,1])
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            # Triangle corners lie on legal cap material; its interior crosses the opening.
            self.write(path, [(0,0,1),(4,0,1),(4,4,1)], [(0,1,2)])
            self.assertFalse(_coverage(path, boxes)['ok'])

    def test_cross_grid_triangles_accepted(self):
        boxes = profile_boxes(OUTER, HOLES, axis='Z', interval=[0,1])
        rectangles,_ = _expected(boxes)
        vertices,quads = _grid_cage(rectangles)
        # Bottom edge side spans x=1 and x=3 grid planes, with only two triangles.
        quads = [q for q in quads if not all(vertices[i][1] == 0 for i in q)]
        base = len(vertices)
        vertices += [(0,0,0),(4,0,0),(4,0,1),(0,0,1)]
        quads.append(list(range(base,base+4)))
        triangles = [t for a,b,c,d in quads for t in [(a,b,c),(a,c,d)]]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            self.write(path,vertices,triangles)
            self.assertTrue(_coverage(path,boxes)['ok'])
            self.write(path,vertices,triangles+[triangles[0]])
            self.assertEqual(_coverage(path,boxes)['reason'], 'overlapping_triangle_coverage')

    def test_missing_and_displaced_surface_fail_closed(self):
        boxes = profile_boxes(OUTER, [], axis='Z', interval=[0,1])
        rectangles,_ = _expected(boxes)
        vertices,quads = _grid_cage(rectangles)
        triangles = [t for a,b,c,d in quads for t in [(a,b,c),(a,c,d)]]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            self.write(path,vertices,triangles[:-1])
            self.assertEqual(_coverage(path,boxes)['reason'], 'incomplete_surface_coverage')
            moved = [(x,y,z+1e-8) for x,y,z in vertices]
            self.write(path,moved,triangles)
            report = check_extruded_profile(path,OUTER,[],axis='Z',interval=[0,1],
                                            tolerance=1e-6)
            self.assertTrue(report['ok'],report)
            self.assertEqual(report['coverage']['transport_max_axis_displacement'], [0,0,1e-8])
            self.assertFalse(_coverage(path,boxes,tolerance=1e-9)['ok'])
            self.assertEqual(_coverage(path,boxes,tolerance=5)['reason'],
                             'unmatched_or_ambiguous_coordinate_plane')
            self.write(path,[(x+7.5e-7,y+7.5e-7,z+7.5e-7) for x,y,z in vertices],triangles)
            self.assertEqual(_coverage(path,boxes,tolerance=1e-6)['reason'],
                             'coordinate_transport_exceeds_tolerance')

    def test_full_domain_void_span_and_extra_plane(self):
        boxes = profile_boxes(OUTER,HOLES,axis='Z',interval=[0,1])
        rectangles,_ = _expected(boxes)
        vertices,quads = _grid_cage(rectangles)
        triangles = [t for a,b,c,d in quads for t in [(a,b,c),(a,c,d)]]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            start = len(vertices)
            vertices += [(0,0,1),(4,0,1),(4,4,1)]
            self.write(path,vertices,triangles+[(start,start+1,start+2)])
            self.assertEqual(_coverage(path,boxes)['reason'], 'triangle_spans_void_or_wrong_plane')
            vertices[-3:] = [(0,0,.5),(4,0,.5),(4,4,.5)]
            self.write(path,vertices,triangles+[(start,start+1,start+2)])
            self.assertEqual(_coverage(path,boxes)['reason'], 'coordinate_plane_count_mismatch')

    def test_invalid_domains(self):
        for holes in [[{'min':[0,1],'max':[2,3]}], HOLES*2]:
            with self.assertRaises(ValueError):
                profile_boxes(OUTER,holes,axis='Z',interval=[0,1])
        with self.assertRaises(ValueError):
            profile_boxes(OUTER,HOLES,axis='z',interval=[0,1])


if __name__ == '__main__':
    unittest.main()
