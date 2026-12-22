"""Literal polygon-loop sampling, shared authoring paths and native persistence."""
import math
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import build_drawing, compile_drawing, edit_profile_corner
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_outline import polygon_loop
from mold._legacy.mesh_program import Parameter, ProgramDocument
from mold._legacy.mesh_solid import Polygon, Sketch, SolidProgram

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def area(points):
    return sum(a[0]*b[1]-b[0]*a[1] for a, b in
               zip(points, points[1:]+points[:1])) / 2


class PolygonLoopTests(unittest.TestCase):
    def test_ellipse_equation_area_and_anchor_preserving_winding(self):
        ccw = polygon_loop((3, 2), center=(5, -4), segments=12)
        cw = polygon_loop((3, 2), center=(5, -4), segments=12, clockwise=True)
        self.assertEqual(ccw[0], [8, -4])
        self.assertEqual(cw, ccw[:1]+list(reversed(ccw[1:])))
        self.assertEqual(len(set(map(tuple, ccw))), 12)
        for x, y in ccw:
            self.assertAlmostEqual(((x-5)/3)**2+((y+4)/2)**2, 1)
        self.assertAlmostEqual(area(ccw), 12*3*2*math.sin(math.tau/12)/2)
        self.assertAlmostEqual(area(cw), -area(ccw))

    def test_rotation_rotates_ellipse_and_keeps_authored_center(self):
        plain = polygon_loop((3, 1), center=(.123456789123, -.234567891234), segments=7)
        rotated = polygon_loop((3, 1), center=(.123456789123, -.234567891234),
                               segments=7, rotation_degrees=37)
        c, s = math.cos(math.radians(37)), math.sin(math.radians(37))
        for original, actual in zip(plain, rotated):
            x, y = original[0]-.123456789123, original[1]+.234567891234
            self.assertAlmostEqual(actual[0], .123456789123+x*c-y*s)
            self.assertAlmostEqual(actual[1], -.234567891234+x*s+y*c)
        # Tiny trig residuals are authored arithmetic, not snapped to an axis.
        four = polygon_loop((1, 1), segments=4)
        self.assertEqual(four[1][0], math.cos(math.pi/2))
        self.assertNotEqual(four[1][0], 0)

    def test_invalid_literal_and_resource_inputs(self):
        cases = [((0, 1), {}), ((-1, 1), {}), ((True, 1), {}),
                 ((float('nan'), 1), {}), ((2**53+1, 1), {}),
                 ((Parameter('r', 1, .5, 2), 1), {}), ((1,), {}),
                 ((1, 2, 3), {}), ({1, 2}, {}), ({'x': 1, 'y': 2}, {}),
                 ((1, 1), dict(center={0, 1})),
                 ((1, 1), dict(center=(1e30, 1e30))), ((1, 1), dict(center=(0, float('inf')))),
                 ((1, 1), dict(segments=True)), ((1, 1), dict(segments=2)),
                 ((1, 1), dict(segments=65)), ((1, 1), dict(clockwise=1)),
                 ((1, 1), dict(rotation_degrees=float('inf'))),
                 ((1e308, 1), dict(center=(1e308, 0)))]
        for radii, kwargs in cases:
            with self.subTest(radii=radii, kwargs=kwargs), self.assertRaises(ValueError):
                polygon_loop(radii, **kwargs)

    def test_same_loop_works_in_sketch_prism_and_plane_capped_drawing(self):
        if not BINARY.is_file():
            self.skipTest('existing release mesh-cli required')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='polygon-loop-', dir=local) as temp:
            out = Path(temp)
            outer = polygon_loop((.15, .08), segments=16)
            hole = polygon_loop((.06, .03), segments=16, clockwise=True)
            expected = area(outer)+area(hole)
            sketch = (SolidProgram().sketch('profile', Sketch(Polygon(outer),
                                                            {'opening': Polygon(hole)}))
                      .extrude('link', 'profile', .02))
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(sketch)
                self.assertAlmostEqual(doc.inspect()['mesh']['signed_volume'], expected*.02, delta=1e-8)
                doc.save(out/'sketch.mesh.json')
            # All three authoring paths consume ordinary literal polygon points.
            prism = compile_drawing(dict(kind='simple_prism', outline=outer, height=.02,
                                         tolerance=1e-6, volume_tolerance=1e-6,
                                         max_triangles=1000))
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(prism)
                self.assertAlmostEqual(doc.inspect()['mesh']['signed_volume'], area(outer)*.02, delta=1e-8)
            spec = dict(kind='plane_capped_profile', outer=outer,
                        holes=[dict(name='opening', points=hole)],
                        lower=[0, 0, 0], upper=[.02, 0, 0], tolerance=1e-6,
                        volume_tolerance=1e-6, max_triangles=1000)
            built = build_drawing(spec, out=out/'drawing', binary=BINARY, reference=True)
            revised = edit_profile_corner(built['paths']['native'], loop='outer', index=0,
                                           expected=outer[0], value=(.16, 0),
                                           out=out/'revised', binary=BINARY, reference=True)
            self.assertEqual(revised['revision'], built['revision']+1)
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                doc.load(out/'sketch.mesh.json')
                points = doc.inspect()['program']['steps'][0]['action']['outer']['points']
                self.assertEqual(points, [list(p) for p in outer])


if __name__ == '__main__':
    unittest.main()
