"""Independent bounded cage tests; native integration uses existing CPU reference CLI."""
from copy import deepcopy
import json
import math
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mold._legacy.mesh_cage_policy import cage_policy
from mold._legacy.mesh_panel_check import check_panels, simple_prism_checks


def cube():
    spec = simple_prism_checks([(0,0),(1,0),(1,1),(0,1)], 1, tolerance=0)['panels']
    return spec['vertices'], spec['faces']


def torus():
    vertices, faces = [], []
    n = 6
    for i in range(n):
        u = 2*math.pi*i/n
        for j in range(n):
            v = 2*math.pi*j/n
            vertices.append([(3+math.cos(v))*math.cos(u),
                             (3+math.cos(v))*math.sin(u), math.sin(v)])
    for i in range(n):
        for j in range(n):
            a,b,c,d = i*n+j, ((i+1)%n)*n+j, ((i+1)%n)*n+(j+1)%n, i*n+(j+1)%n
            faces += [[a,b,c], [a,c,d]]
    return vertices, faces


class CagePolicyTests(unittest.TestCase):
    def policy(self, vertices, faces, **options):
        return cage_policy(vertices, faces, **dict(tolerance=1e-6, max_triangles=200, **options))

    def test_cube_counts_bounds_outward_and_independent_copy(self):
        vertices, faces = cube()
        policy = self.policy(vertices, faces)
        self.assertEqual(cage_policy(vertices, faces, tolerance=1e-6,
                                     max_triangles=4000)['checks']['max_triangles'], 4000)
        checks = policy['checks']
        self.assertEqual(checks['components'], 1)
        self.assertEqual(checks['boundary_loop_count'], 0)
        self.assertEqual(checks['euler_characteristic'], 2)
        self.assertEqual(checks['bounds'], {'min':[0,0,0], 'max':[1,1,1], 'tolerance':1e-6})
        self.assertEqual(checks['volume'], {'outward':True})
        vertices[0][0] = 10
        faces[0].reverse()
        self.assertEqual(policy['export_checks']['panels']['vertices'][0], [0,0,0])
        self.assertNotEqual(policy['export_checks']['panels']['faces'][0], faces[0])

    def test_genus_is_derived(self):
        self.assertEqual(self.policy(*torus())['checks']['euler_characteristic'], 0)

    def test_bad_shapes_numbers_indices_and_caps(self):
        vertices, faces = cube()
        cases = [([], faces), (vertices, []), (vertices+[[4,4,4]], faces),
                 (vertices*33, faces), (vertices, faces*43),
                 (vertices, [[0,1,2]*22]+faces[1:]),
                 (vertices, [list(range(64))]*17)]
        for value in (True, math.nan, math.inf, 1e31, 2**54+1, 10**400):
            bad = deepcopy(vertices); bad[0][0] = value
            cases.append((bad, faces))
        for value in (True, -1, len(vertices), 0.0, '0'):
            bad = deepcopy(faces); bad[0][0] = value
            cases.append((vertices, bad))
        bad = deepcopy(faces); bad[0][0] = bad[0][1]
        cases.append((vertices, bad))
        for points, loops in cases:
            with self.subTest(points=repr(points)[:60], loops=repr(loops)[:60]):
                with self.assertRaises(ValueError): self.policy(points, loops)
        for tolerance in (True, -1, math.nan, math.inf, 1e31):
            with self.assertRaises(ValueError):
                cage_policy(vertices, faces, tolerance=tolerance, max_triangles=200)
        for limit in (True, 0, 11, 2.5, -1, 2**63):
            with self.assertRaises(ValueError):
                cage_policy(vertices, faces, tolerance=1e-6, max_triangles=limit)

    def test_open_inward_orientation_nonmanifold_and_disconnected(self):
        vertices, faces = cube()
        bad = deepcopy(faces); bad[0].reverse()
        cases = [(vertices, faces[1:]), (vertices, [f[::-1] for f in faces]),
                 (vertices, bad), (vertices, faces+[faces[0]])]
        separate = vertices+[[x+3,y,z] for x,y,z in vertices]
        cases.append((separate, faces+[[i+8 for i in f] for f in faces]))
        for points, loops in cases:
            with self.assertRaises(ValueError): self.policy(points, loops)

    def test_edge_manifold_with_pinched_vertex_rejects_link(self):
        vertices, faces = torus()
        # Identify two vertices whose neighbor sets are disjoint. Edge uses and
        # shell connectivity remain valid, but the merged vertex has two links.
        remove = 3*6+3
        faces = [[0 if i == remove else i-(i > remove) for i in face] for face in faces]
        del vertices[remove]
        with self.assertRaisesRegex(ValueError, 'vertex link'):
            self.policy(vertices, faces)

    def test_nonplanar_non_simple_and_coordinate_collapse(self):
        vertices, faces = cube()
        bad = deepcopy(vertices); bad[6][2] += .1
        with self.assertRaisesRegex(ValueError, 'nonplanar'):
            self.policy(bad, faces)
        bad = deepcopy(faces); bad[0][1],bad[0][2] = bad[0][2],bad[0][1]
        with self.assertRaises(ValueError): self.policy(vertices, bad)
        flat = [[0,0,0], [1,0,0], [0,1,0], [1,1,0]]
        tetra_faces = [[0,2,1], [0,1,3], [1,2,3], [2,0,3]]
        with self.assertRaisesRegex(ValueError, 'positive exact signed volume'):
            self.policy(flat, tetra_faces)
        bad = deepcopy(vertices); bad[1] = bad[0][:]
        with self.assertRaisesRegex(ValueError, 'identical'):
            self.policy(bad, faces)

    def test_retained_v5_c03_c05_authored_initial_and_edit_panels(self):
        # Only the named retained cases are read; no benchmark driver is rerun.
        local = ROOT/'artifacts/local'; local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='cage-policy-retained-', dir=local) as out:
            for case in ('c03', 'c05'):
                archive = ROOT/f'benchmarks/agent-modeling/confirmation-results/v5/{case}-kernel.tar.gz'
                with tarfile.open(archive) as stored:
                    def read(name): return json.load(stored.extractfile(name))
                    if case == 'c03':
                        target = read('edit/requested-edit.json')['export_checks']['panels']
                        edited = target['vertices']; faces = target['faces']
                        dims = read('initial/construction-target.json')
                        initial = [[x,y,0.] for x in dims['X'] for y in dims['Y']]
                        initial += [[x,y,dims['base']+dims['F'][i]+dims['G'][j]]
                                    for i,x in enumerate(dims['X']) for j,y in enumerate(dims['Y'])]
                    else:
                        target = read('initial/authored-geometry.json')
                        initial,faces = target['points'], target['faces']
                        edited = deepcopy(initial)
                        for patch in read('edit/patches.json'):
                            index,axis = patch['path'][3:5]
                            edited[index][axis] += patch['value']
                    for phase,points,obj_name in [('initial',initial,'initial/model.obj'),
                                                  ('edited',edited,'edit/revised.obj')]:
                        with self.subTest(case=case, phase=phase):
                            policy = self.policy(points, faces)
                            path = Path(out)/f'{case}-{phase}.obj'
                            path.write_bytes(stored.extractfile(obj_name).read())
                            result = check_panels(path, **policy['export_checks']['panels'])
                            self.assertTrue(result['ok'], result)

    def test_initial_native_build_and_wrong_independent_target(self):
        from mold._legacy.mesh_author import build
        from mold._legacy.mesh_indexed import indexed_surface
        from mold._legacy.mesh_program import Program
        binary = ROOT/'target/release/mesh-cli'
        if not binary.is_file(): self.skipTest('existing release CLI required')
        vertices,faces = cube()
        program = Program().add('cage', indexed_surface(vertices,faces))
        local = ROOT/'artifacts/local'; local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='cage-policy-native-', dir=local) as out:
            report = build(program, binary=binary, reference=True, verify=True,
                           out=Path(out)/'good', **self.policy(vertices,faces))
            self.assertTrue(report['ok'])
            # Keep valid topology but author a different, planar scaled target.
            wrong = [[x,y,z*1.1] for x,y,z in vertices]
            with self.assertRaises(ValueError):
                build(program, binary=binary, reference=True, out=Path(out)/'wrong',
                      **self.policy(wrong,faces))


if __name__ == '__main__':
    unittest.main()
