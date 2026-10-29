"""Engine-free independent geometry oracle calibration and negative controls."""
import copy
import struct
import unittest
from connected_surface_canopy import recipe,fixture,PARTS
from verify_connected_surfaces import canopy_sheet,shell,gutter,expected_geometry,geometry_checks,quad_triangles,surface_area,signed_volume

def synthetic_mesh(points,faces,stage=0):
    vertices={str(i+1):[p[0]+stage,p[1],p[2]] for i,p in enumerate(points)};edges={};out={}
    for i,f in enumerate(faces,1):
        ids=[v+1 for v in f];out[str(i)]=dict(vertices=ids,corner_uvs=[[0,0]]*len(ids),material=0,hole_starts=[],quad_diagonal='zero_two')
        for a,b in zip(ids,ids[1:]+ids[:1]):edges[tuple(sorted((a,b)))]=dict(vertices=sorted((a,b)),seam=False,crease=0)
    return dict(vertices=vertices,faces=out,edges={str(i):e for i,e in enumerate(edges.values(),1)})
def assembly(spec):
    result=dict(parts={name:dict(mesh=synthetic_mesh(*expected_geometry(spec['controls'],name),16*i)) for i,name in enumerate(PARTS,1)},instances=[dict(name=i['name'],frame=copy.deepcopy(i['placement']['frame'])) for i in spec['assembly']['instances']])
    for i in result['instances']:i['frame']['translation']=[struct.unpack('<f',struct.pack('<f',v))[0] for v in i['frame']['translation']]
    return result

class ConnectedSurfaceTests(unittest.TestCase):
    def test_fixture_reproducible(self):
        self.assertEqual(recipe()['program'],fixture())
    def test_flat_shell_analytic_volume(self):
        # A flat rectangle calibrated independently as length*width*thickness.
        p=[[0,0,0],[2,0,0],[2,3,0],[0,3,0]];f=[[0,1,2,3]]
        q,g,n,uses=shell(p,f,.1)
        self.assertAlmostEqual(signed_volume(quad_triangles(q,g)),.6)
        self.assertAlmostEqual(surface_area(quad_triangles(q,g)),13.)
        self.assertEqual(n,[[0.,0.,1.]]*4)
    def test_full_oracle_both_controls(self):
        for changed in [False,True]:
            spec=recipe(changed);report=geometry_checks(spec,assembly(spec))
            self.assertEqual(report['roof']['counts'],[70,136,68])
            self.assertEqual(report['gutter']['counts'],[20,31,12])
    def test_sheet_connection_and_boundary_counts(self):
        p,f=canopy_sheet(recipe()['controls']);q,g,n,uses=shell(p,f,.1)
        self.assertEqual((len(p),len(f)),(35,24))
        self.assertEqual(sum(len(v)==1 for v in uses.values()),20)
        self.assertEqual(sum(len(v)==2 for v in uses.values()),38)
    def test_flat_variable_gutter_area(self):
        c=recipe()['controls'];c.update(curvature=0,gutter_end_width=.3,gutter_end_depth=.15)
        p,f=gutter(c)
        self.assertAlmostEqual(surface_area(quad_triangles(p,f)),6*(.3+2*.15))
    def test_displacement_frame_volume_and_missing_face_negative_controls(self):
        spec=recipe();a=assembly(spec)
        for mode in ['vertex','frame','face']:
            bad=copy.deepcopy(a)
            if mode=='vertex':next(iter(bad['parts']['roof']['mesh']['vertices'].values()))[0]+=.01
            elif mode=='frame':bad['instances'][0]['frame']['translation'][2]+=.01
            else:bad['parts']['roof']['mesh']['faces'].pop('1')
            with self.assertRaises(AssertionError):geometry_checks(spec,bad)
    def test_rounding_is_audited_against_frozen_thickness(self):
        # Stage translation is independently represented as f32. Retain the
        # changed-control negative calibration instead of relaxing its bound.
        for changed in [False,True]:
            spec=recipe(changed);a=assembly(spec)
            for part in a['parts'].values():
                for p in part['mesh']['vertices'].values():
                    p[:]=[struct.unpack('<f',struct.pack('<f',v))[0] for v in p]
            if changed:
                with self.assertRaises(AssertionError) as rejection:geometry_checks(spec,a)
                self.assertEqual(rejection.exception.args[0][0],'paired normal thickness')
            else:
                report=geometry_checks(spec,a)
                self.assertLessEqual(report['roof']['maximum_paired_normal_thickness_residual'],8e-7)

if __name__=='__main__':unittest.main()
