"""Independent plane profile analytic integration and triangulation-neutral audit."""
from copy import deepcopy
from fractions import Fraction as F
from pathlib import Path
import sys
import tempfile
import unittest
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_plane_profile_policy import plane_capped_profile_policy, check_plane_capped_profile
from mold._legacy.mesh_export_checks import check_export


def target():
    return dict(outer=[[0,0],[4,0],[4,4],[0,4]],
                holes=[{'name':'opening','points':[[1,1],[1,3],[3,3],[3,1]]}],
                lower=[0,.125,0],upper=[1,.25,.125],tolerance=1e-6,max_triangles=100)


def triangulated(spec,alternate=False):
    loops=[spec['outer']]+[hole['points'] for hole in spec['holes']]
    xy=[p for loop in loops for p in loop]
    vertices=[[x,y,(plane[0]+plane[1]*x)+plane[2]*y]
              for plane in (spec['lower'],spec['upper']) for x,y in xy]
    if spec['holes']:
        quads=[[0,1,7,4],[1,2,6,7],[2,3,5,6],[3,0,4,5]]
        cap=[]
        for a,b,c,d in quads:
            cap += [[a,b,d],[b,c,d]] if alternate else [[a,b,c],[a,c,d]]
    elif len(xy)==6:
        cap=[[0,1,3],[1,2,3],[0,3,5],[3,4,5]]
    else:
        cap=[[0,i,i+1] for i in range(1,len(xy)-1)]
    n=len(xy)
    triangles=[list(reversed(t)) for t in cap]+[[i+n for i in t] for t in cap]
    start=0
    for loop in loops:
        indices=list(range(start,start+len(loop)));start+=len(loop)
        for a,b in zip(indices,indices[1:]+indices[:1]):
            triangles += [[a,b,b+n],[a,b+n,a+n]]
    return vertices,triangles


class PlaneProfileTests(unittest.TestCase):
    def audit(self,spec,vertices,triangles,dispatch=False):
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'mesh.obj'
            path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in vertices)
                            + ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
            if dispatch:
                return check_export(path,plane_capped_profile_policy(**spec,volume_tolerance=1e-4)['export_checks'],mesh={},scale=1)
            return check_plane_capped_profile(path,**spec)

    def test_exact_volume_first_moments_bounds_genus(self):
        result=plane_capped_profile_policy(**target(),volume_tolerance=0)
        self.assertEqual(result['checks']['volume'],{'min':18.,'max':18.})
        self.assertEqual(result['checks']['euler_characteristic'],0)
        self.assertEqual(result['checks']['bounds']['min'],[0,0,0])
        self.assertEqual(result['checks']['bounds']['max'],[4,4,2.5])
        self.assertEqual(result['export_checks']['plane_capped_profile']['holes'],target()['holes'])

    def test_arbitrary_cap_diagonals_and_permuted_vertices_faces(self):
        for alternate in (False,True):
            vertices,triangles=triangulated(target(),alternate)
            self.assertTrue(self.audit(target(),vertices,triangles)['ok'])
            n=len(vertices);vertices.reverse()
            triangles=[[n-1-i for i in triangle] for triangle in reversed(triangles)]
            self.assertTrue(self.audit(target(),vertices,triangles)['ok'])
        self.assertTrue(self.audit(target(),*triangulated(target()),dispatch=True)['plane_capped_profile']['ok'])

    def test_concave_outline_and_slope_volume(self):
        spec=target();spec['outer']=[[0,0],[3,0],[3,1],[1,1],[1,3],[0,3]];spec['holes']=[]
        self.assertTrue(self.audit(spec,*triangulated(spec))['ok'])
        policy=plane_capped_profile_policy(**spec,volume_tolerance=0)
        # L area=5, first moments both 11/2, thickness=1+(x+y)/8.
        self.assertEqual(policy['checks']['volume'],{'min':6.375,'max':6.375})

    def test_reject_cap_wall_hole_and_extra_geometry_defects(self):
        vertices,triangles=triangulated(target())
        defects=[]
        reversed_cap=deepcopy(triangles);reversed_cap[0].reverse();defects.append((vertices,reversed_cap))
        duplicate=deepcopy(triangles);duplicate[1]=duplicate[0];defects.append((vertices,duplicate))
        filled=deepcopy(triangles);filled[8]=[12,15,14];defects.append((vertices,filled))
        wrongwall=deepcopy(triangles);wrongwall[-1]=[0,1,9];defects.append((vertices,wrongwall))
        defects += [(vertices,triangles[:-1]),(vertices,triangles+[[8,9,10]]),
                    (vertices+[[2,2,99]],triangles)]
        shifted=deepcopy(vertices);shifted[8][2]+=.01;defects.append((shifted,triangles))
        for points,faces in defects:
            with self.subTest(points=len(points),faces=len(faces)):
                self.assertFalse(self.audit(target(),points,faces)['ok'])

    def test_strict_domain_precision_names_and_bounds(self):
        original=target()
        for fields in [dict(outer=list(reversed(original['outer']))),
                       dict(outer=[[0,0],[4,0],[4,4],[2,0],[0,4]]),
                       dict(outer=[[0,0],[2,0],[4,0],[4,4],[0,4]]),
                       dict(holes=[{'name':'outer','points':original['holes'][0]['points']}]),
                       dict(holes=[{'name':'9bad','points':original['holes'][0]['points']}]),
                       dict(holes=[{'name':'bad','points':[[0,1],[1,2],[1,1]]}]),
                       dict(holes=original['holes']*2),dict(upper=[-1,0,0]),
                       dict(lower=[float('nan'),0,0]),dict(max_triangles=1),
                       dict(coordinate_bound=1),dict(coordinate_bound=0),
                       dict(max_rounding_error=-1),dict(tolerance=10),
                       dict(outer=[[1,0],[1+1e-8,0],[4,4],[0,4]])]:
            with self.subTest(fields=fields),self.assertRaises(ValueError):
                plane_capped_profile_policy(**{**original,**fields},volume_tolerance=1e-4)
        nested=deepcopy(original)
        nested['holes'].append({'name':'nested','points':[[1.5,1.5],[1.5,2],[2,2],[2,1.5]]})
        with self.assertRaisesRegex(ValueError,'nest|overlap'):
            plane_capped_profile_policy(**nested,volume_tolerance=1e-4)
        touching=deepcopy(original)
        touching['holes'][0]['points'][0]=[0,1]
        with self.assertRaises(ValueError):
            plane_capped_profile_policy(**touching,volume_tolerance=1e-4)

    def test_short_obj_decimals_keep_export_tolerance_separate_from_native_precision(self):
        exact_f32=0.10000000149011612
        spec=dict(outer=[[exact_f32,0],[1,0],[1,1],[exact_f32,1]],holes=[],
                  lower=[0,0,0],upper=[1,0,0],tolerance=1e-7,
                  max_rounding_error=0,max_triangles=12)
        vertices,triangles=triangulated(spec)
        self.assertTrue(self.audit(spec,vertices,triangles)['ok'])
        for point in vertices:
            if point[0]==exact_f32:point[0]=.1
        self.assertTrue(self.audit(spec,vertices,triangles)['ok'])
        bad=deepcopy(spec);bad['outer'][0][0]=.1
        with self.assertRaisesRegex(ValueError,'rounding_error'):
            plane_capped_profile_policy(**bad,volume_tolerance=1e-5)

    def test_unchanged_volume_interval_and_mutation_isolation(self):
        spec=target();spec['upper'][0]=1.1
        result=plane_capped_profile_policy(**spec,volume_tolerance=1e-5)
        center=F(18)+12*(F(1.1)-1)
        interval=result['checks']['volume']
        self.assertLessEqual(center-F(interval['min']),F(1e-5))
        self.assertLessEqual(F(interval['max'])-center,F(1e-5))
        spec['outer'][0][0]=99
        self.assertEqual(result['export_checks']['plane_capped_profile']['outer'][0],[0,0])


if __name__=='__main__':unittest.main()
