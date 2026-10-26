"""Independent section, volume, position and oriented-topology oracle faults."""
import copy
import unittest

from verify_profile_solid_construction import STATIONS, acceptance_complete, expected_points, gate, integral, rings, section_area
from verify_planar_offset_modeling import compare_points, signed_area


def draft_mesh():
    points=expected_points('draft')
    vertices={str(i):p for i,p in enumerate(points)}
    bottom=list(range(10));top=list(range(10,20))
    faces={}
    def face(ids,holes=None):
        faces[str(len(faces))]=dict(vertices=ids,hole_starts=holes or [],corner_uvs=[points[i][:2] for i in ids],material=3)
    face(list(reversed(bottom[:6]))+list(reversed(bottom[6:])),[6])
    face(top,[6])
    for start,n in ((0,6),(6,4)):
        for k in range(n):
            a=start+k;b=start+(k+1)%n
            face([a,b,b+10,a+10])
    edge_pairs={tuple(sorted((a,b))) for f in faces.values() for ring in ([f['vertices'][:6],f['vertices'][6:]] if f['hole_starts'] else [f['vertices']]) for a,b in zip(ring,ring[1:]+ring[:1])}
    return dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(e)) for i,e in enumerate(sorted(edge_pairs))},game_attributes=dict(colors={k:[[.25,.5,.75,1.]]*len(f['vertices']) for k,f in faces.items()},uv1={k:[points[v][:2] for v in f['vertices']] for k,f in faces.items()}))


class ProfileSolidOracle(unittest.TestCase):
    def test_affine_sections_include_hole(self):
        for d in (-.625,-.4375,0.,.375,.625):
            outer,slot=rings(d,0.)
            self.assertAlmostEqual(signed_area(outer)+signed_area(slot),section_area(d))
            self.assertLess(signed_area(slot),0.)
        self.assertEqual(section_area(0.),106.)

    def test_analytic_volumes_and_ledge(self):
        self.assertEqual(integral([(0.,0.),(3.,.375)]),348.375)
        self.assertEqual(integral(STATIONS),418.25)
        for wall,want in ((.5,134.84375),(.625,155.09375)):
            self.assertEqual(integral(STATIONS)-integral([(z,d-wall) for z,d in STATIONS],.5),want)
        self.assertEqual(integral([(0.,0.),(3.,.375),(3.,.625)]),348.375)
        self.assertEqual(integral([(0.,0.),(4.,.25)]),451.)
        self.assertEqual(integral(STATIONS[:-1]+[(4.,.625)]),488.125)
        combined=[(0.,0.),(3.,.25),(3.,.625),(4.,.625)]
        self.assertEqual(integral(combined)-integral([(z,d-.625) for z,d in combined],.5),171.6875)
        points=expected_points('hollow-controls',.625,combined)
        self.assertEqual(len(points),80)
        self.assertIn([7.625,7.625,3.],points)
        self.assertIn([.625-.5/12,.625-.5/12,.5],points)

    def test_ring_positions_and_floor_interpolation(self):
        points=expected_points('hollow')
        self.assertEqual(len(points),80)
        self.assertIn([.4375,.4375,.5],points)
        mesh=dict(vertices={str(i):p for i,p in enumerate(points)})
        self.assertEqual(compare_points(mesh,points),0.)
        with self.assertRaises(AssertionError):compare_points(mesh,expected_points('hollow',.625))
        damaged=copy.deepcopy(mesh);damaged['vertices']['0'][0]+=.00001
        with self.assertRaises(AssertionError):compare_points(damaged,points)

    def test_collect_volume_failure_retains_strict_gate(self):
        mesh=draft_mesh()
        for i in range(10,20):
            mesh['vertices'][str(i)][2]+=1e-7
        report=gate(mesh,'draft',collect_quality=True)
        self.assertGreater(report['absolute_volume_error'],2e-6)
        self.assertFalse(report['volume_gate_passed'])
        self.assertTrue(report['position_gate_passed'])
        self.assertFalse(report['quality_passed'])
        with self.assertRaises(AssertionError):gate(mesh,'draft')
        self.assertFalse(acceptance_complete({'reference':{'acceptance_complete':report['quality_passed']},'gpu':{'acceptance_complete':True}}))
        self.assertFalse(acceptance_complete({'reference':{'acceptance_complete':True}},baseline=True))

    def test_closed_genus_one_and_faults(self):
        mesh=draft_mesh();report=gate(mesh,'draft')
        self.assertEqual(report['euler_characteristic'],0)
        self.assertEqual(report['signed_volume'],348.375)
        for mutate in ('winding','material','color','missing_uv','hole','uv0_zero','uv1_zero'):
            bad=copy.deepcopy(mesh)
            if mutate=='winding':bad['faces']['2']['vertices'].reverse()
            elif mutate=='material':bad['faces']['0']['material']=4
            elif mutate=='color':bad['game_attributes']['colors']['0'][0]=[0.,0.,0.,1.]
            elif mutate=='missing_uv':del bad['game_attributes']['uv1']['0']
            elif mutate=='hole':bad['faces']['0']['hole_starts']=[]
            elif mutate=='uv0_zero':bad['faces']['0']['corner_uvs']=[[0.,0.]]*10
            else:bad['game_attributes']['uv1']['0']=[[0.,0.]]*10
            with self.subTest(mutate=mutate),self.assertRaises(AssertionError):gate(bad,'draft')


if __name__=='__main__':unittest.main()
