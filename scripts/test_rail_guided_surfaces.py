"""Independent f64 canopy/sheet/closed-support oracle calibration; no executor."""
import copy
import math
import struct
import unittest
from verify_rail_guided_surfaces import (
    recipe, rails, roof_rows, gutter_rows, beam_rows, sampled_rectangle,
    surface_area, triangles, signed_volume, geometry_checks, support_anchor_check, PARTS,
)

def synthetic_part(rows,stage,closed):
    points=[[p[0]+stage,p[1],p[2]] for row in rows for p in row]
    lookup={tuple(p):i+1 for i,p in enumerate(points)}
    vertices={str(i+1):p for i,p in enumerate(points)}
    faces={};edges={}
    generated=triangles(rows,closed)
    if closed:
        n=len(rows[0]);generated=generated[:-2*(n-2)]+[tuple(reversed(rows[0])),tuple(rows[-1])]
    for i,t in enumerate(generated,1):
        ids=[lookup[(p[0]+stage,p[1],p[2])] for p in t]
        faces[str(i)]=dict(vertices=ids,corner_uvs=[[0,0]]*len(ids),material=0,hole_starts=[])
        for a,b in zip(ids,ids[1:]+ids[:1]):edges[tuple(sorted([a,b]))]=dict(vertices=sorted([a,b]),seam=False,crease=0)
    return dict(vertices=vertices,faces=faces,edges={str(i):e for i,e in enumerate(edges.values(),1)})

def synthetic_assembly(spec):
    c=spec['controls'];unrelated=[[[x,y,z] for y,z in [[-.15,-.15],[.15,-.15],[.15,.15],[-.15,.15]]] for x in [0,1]]
    rows=[roof_rows(c),gutter_rows(c,-1),gutter_rows(c,1),beam_rows(c),unrelated]
    parts={n:dict(mesh=synthetic_part(r,16*i,n in ['beam','unrelated'])) for i,(n,r) in enumerate(zip(PARTS,rows),1)}
    instances=copy.deepcopy([dict(name=i['name'],frame=i['placement']['frame']) for i in spec['assembly']['instances']])
    for instance in instances:
        instance['frame']['translation']=[struct.unpack('<f',struct.pack('<f',v))[0] for v in instance['frame']['translation']]
    return dict(parts=parts,instances=instances)

class RailSurfaceOracleTests(unittest.TestCase):
    def test_analytic_flat_widening_sheet_and_gutter(self):
        c=recipe()['controls'];c.update(curvature=0,arch=0)
        r=roof_rows(c)
        # Independent trapezoid area from first/last physical paired widths.
        expected=(math.dist(r[0][0],r[0][-1])+math.dist(r[-1][0],r[-1][-1]))/2*(r[-1][0][1]-r[0][0][1])
        self.assertAlmostEqual(surface_area(triangles(r)),expected)
        g=gutter_rows(c,-1)
        rail_length=math.dist(rails(c,-1)[0],rails(c,-1)[-1])
        self.assertAlmostEqual(surface_area(triangles(g)),rail_length*(c['gutter_width']+2*c['gutter_depth']))
    def test_rectangle_samples_preserve_authored_corners(self):
        r=sampled_rectangle(2,4)
        self.assertEqual(r[::2],[[-1,-2],[1,-2],[1,2],[-1,2]])
    def test_closed_support_positive_volume_and_exact_station_count(self):
        r=beam_rows(recipe()['controls'])
        self.assertEqual([len(row) for row in r],[8,8,8])
        self.assertGreater(signed_volume(triangles(r,True)),0)
        self.assertAlmostEqual(r[0][0][0],-.16/math.sqrt(2))
        self.assertAlmostEqual(r[0][0][1],-.16/math.sqrt(2))
    def test_full_oracle_and_open_boundary_topology_both_controls(self):
        for changed in [False,True]:
            s=recipe(changed);reports=geometry_checks(s,synthetic_assembly(s))
            self.assertEqual(reports['roof']['counts'],[25,56,32])
            self.assertEqual(reports['roof']['boundary_edges'],16)
            self.assertEqual(reports['gutter_left']['boundary_edges'],12)
            self.assertNotIn('signed_volume',reports['roof'])
    def test_represented_f32_positions_remain_within_frozen_bounds(self):
        for changed in [False,True]:
            spec=recipe(changed);assembly=synthetic_assembly(spec)
            for part in assembly['parts'].values():
                part['mesh']['vertices']={name:[struct.unpack('<f',struct.pack('<f',v))[0] for v in p] for name,p in part['mesh']['vertices'].items()}
            report=geometry_checks(spec,assembly)
            self.assertLess(report['beam']['support_centroid_anchor_error'],2e-5)
    def test_anchor_uses_measured_cap_and_actual_frame(self):
        s=recipe();a=synthetic_assembly(s);mesh=a['parts']['beam']['mesh']
        frame=next(i for i in a['instances'] if i['name']=='beam')['frame'];anchor=[-2,0,3]
        original=support_anchor_check(mesh,frame,anchor)
        self.assertLess(original['support_centroid_anchor_error'],2e-5)
        moved=copy.deepcopy(mesh)
        caps=[f for f in moved['faces'].values() if len(f['vertices'])==8]
        end=max(caps,key=lambda f:sum(moved['vertices'][str(v)][2] for v in f['vertices']))
        for v in end['vertices']:moved['vertices'][str(v)][0]+=.01
        with self.assertRaises(AssertionError):support_anchor_check(moved,frame,anchor)
        # An equal opposite frame translation restores this measured centroid;
        # a check based only on the authored endpoint would still fail here.
        corrected=copy.deepcopy(frame);corrected['translation'][0]-=.01
        self.assertLess(support_anchor_check(moved,corrected,anchor)['support_centroid_anchor_error'],2e-5)
    def test_controls_and_fixture_are_independent(self):
        a,b=recipe(),recipe(True)
        self.assertEqual(a['controls']['width'],4)
        self.assertEqual(b['controls']['width'],5)
        self.assertNotEqual(roof_rows(a['controls']),roof_rows(b['controls']))
        self.assertEqual(a['assembly']['instances'][-1],b['assembly']['instances'][-1])
    def test_changed_frame_and_geometry_are_rejected(self):
        s=recipe();a=synthetic_assembly(s)
        bad=copy.deepcopy(a);bad['instances'][0]['frame']['translation'][2]+=.01
        with self.assertRaises(AssertionError):geometry_checks(s,bad)
        bad=copy.deepcopy(a);next(iter(bad['parts']['roof']['mesh']['vertices'].values()))[2]+=.01
        with self.assertRaises(AssertionError):geometry_checks(s,bad)

if __name__=='__main__':unittest.main()
