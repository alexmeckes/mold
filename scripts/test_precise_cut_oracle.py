"""Engine-free analytic calibrations of the independent cutting oracle."""
import unittest
import precise_cut_oracle as oracle


def box(lo=(0.,0.,0.),hi=(2.,2.,2.)):
    points=[[x,y,z] for z in (lo[2],hi[2]) for y in (lo[1],hi[1]) for x in (lo[0],hi[0])]
    faces=((0,2,3,1),(4,5,7,6),(0,1,5,4),(2,6,7,3),(0,4,6,2),(1,3,7,5))
    return [triangle for face in faces for triangle in oracle.fan([points[i] for i in face])]


class CuttingOracleTests(unittest.TestCase):
    def test_oblique_closed_clip_has_analytic_volume_and_no_mutation(self):
        mesh=box();before=repr(mesh)
        plane=dict(origin=[1.,0.,0.],normal=[1.,0.,.25])
        # The cross section in x,z has width 1-z/4 over 0<=z<=2.
        low=oracle.clipped_chain(mesh,plane)
        high=oracle.clipped_chain(mesh,plane,True)
        self.assertAlmostEqual(oracle.volume(mesh),8.,places=13)
        self.assertAlmostEqual(oracle.volume(low),3.,places=13)
        self.assertAlmostEqual(oracle.volume(high),5.,places=13)
        self.assertEqual(repr(mesh),before)

    def test_hollow_annular_clip_subtracts_signed_bore(self):
        tube=box()+[tuple(reversed(t)) for t in box((.5,.5,0.),(1.5,1.5,2.))]
        plane=dict(origin=[0.,0.,.75],normal=[0.,0.,1.])
        self.assertAlmostEqual(oracle.volume(tube),6.,places=13)
        self.assertAlmostEqual(oracle.volume(oracle.clipped_chain(tube,plane)),2.25,places=13)
        loops=oracle.section_loops(oracle.section_segments(tube,plane))
        self.assertEqual(len(loops),2)
        self.assertAlmostEqual(abs(oracle.section_area(loops,plane['normal'])),3.,places=13)

    def test_convex_prism_volume_and_source_difference_partition(self):
        profile=[[.25,.25,-.25],[1.25,.25,-.25],[1.25,1.25,-.25],[.25,1.25,-.25]]
        planes=oracle.prism_planes(profile,[0.,0.,1.],3.)
        self.assertAlmostEqual(oracle.volume(oracle.convex_intersection(box(),planes)),2.,places=12)
        triangle=[[-1.,0.,0.],[2.,0.,0.],[0.,2.,0.]]
        kept=sum(oracle.area(t) for poly in oracle.difference_fragments(triangle,planes) for t in oracle.fan(poly))
        inside=list(triangle)
        for p in planes:inside=oracle.clip_polygon(inside,p)
        self.assertAlmostEqual(kept+sum(oracle.area(t) for t in oracle.fan(inside)),oracle.area(triangle),places=13)

    def test_prism_direction_normalization_and_winding_are_explicit(self):
        profile=[[.25,.25,-.25],[1.25,.25,-.25],[1.25,1.25,-.25],[.25,1.25,-.25]]
        expected=oracle.volume(oracle.convex_intersection(box(),oracle.prism_planes(profile,[0,0,1],3)))
        actual=oracle.volume(oracle.convex_intersection(box(),oracle.prism_planes(profile[::-1],[0,0,7],3)))
        self.assertAlmostEqual(actual,expected,places=13)

    def test_section_rejects_original_vertex_contact(self):
        with self.assertRaises(AssertionError):
            oracle.section_segments(box(),dict(origin=[0,0,0],normal=[0,0,1]))


class FrozenCuttingFixtureTests(unittest.TestCase):
    def test_original_joined_sources_and_controls_are_hash_bound(self):
        import precise_cut_intake as fixture
        frozen=fixture.frozen_original()
        for changed,label in ((False,'baseline'),(True,'changed')):
            current=fixture.features('intake',changed)
            self.assertEqual(current[:-3],frozen['connections']['intake'][label])
            self.assertEqual(current[0]['operation']['params']['segments'],24 if changed else 16)
            audit=fixture.clearance_audit(changed)
            self.assertGreater(audit['minimum_original_vertex_plane_distance'],1e-7)
            self.assertGreater(audit['source_faces_intersected'],1)
            profile=fixture.controls(changed)['profile']
            normal=oracle.cross(oracle.sub(profile['profile'][1],profile['profile'][0]),oracle.sub(profile['profile'][2],profile['profile'][1]))
            self.assertGreater(oracle.dot(normal,profile['direction']),0)

    def test_analytic_small_controls_have_independent_material_volumes(self):
        import precise_cut_intake as fixture
        for changed in (False,True):
            height=2.5 if changed else 2.
            trim=fixture.expected('trim',changed)
            cut_height=1.25 if changed else 1.
            self.assertAlmostEqual(trim['final_duct_volume'],3*(cut_height-.125),places=12)
            bisect=fixture.expected('bisect',changed)
            self.assertAlmostEqual(bisect['negative_volume']+bisect['positive_volume_before_profile'],3*height,places=12)
            profile=fixture.expected('profile',changed)
            self.assertAlmostEqual(profile['removed_profile_volume'],.5*1.*.5,places=12)
            self.assertAlmostEqual(profile['final_duct_volume'],3*height-.25,places=12)


class AuthoredEdgeOracleTests(unittest.TestCase):
    def fixture(self):
        before=dict(vertices={'1':[0.,0.,0.],'2':[2.,0.,0.],'3':[2.,2.,0.],'4':[0.,2.,0.]},
            edges={str(i):dict(vertices=list(pair),seam=False,crease=.75 if i==0 else 0.)
                for i,pair in enumerate(((1,2),(2,3),(3,4),(4,1)))})
        after=dict(vertices={'1':[0.,0.,.25],'5':[1.,0.,.25],'6':[1.,2.,.25],'4':[0.,2.,.25]},
            faces={'10':dict(vertices=[1,5,6,4],corner_uvs=[[0.,0.],[1.,0.],[1.,1.],[0.,1.]])},
            edges={str(i):dict(vertices=list(pair),seam=False,crease=.75 if i==0 else 0.)
                for i,pair in enumerate(((1,5),(5,6),(6,4),(4,1)))})
        return before,after

    def test_shifted_authored_descendants_keep_exact_crease_and_seam(self):
        import copy
        import precise_cut_intake as fixture
        before,after=self.fixture()
        report=fixture.edge_attribute_gate(before,after,[0.,0.,.25],set())
        self.assertEqual(report['authored_descendant_edges'],3)
        self.assertEqual(report['new_edges_with_zero_crease'],1)
        for edge,field,value in (('0','crease',.5),('0','seam',True),('1','crease',.25)):
            damaged=copy.deepcopy(after);damaged['edges'][edge][field]=value
            with self.assertRaises(AssertionError):fixture.edge_attribute_gate(before,damaged,[0.,0.,.25],set())

    def test_cap_chart_override_preserves_authored_crease(self):
        import precise_cut_intake as fixture
        before,after=self.fixture()
        for edge in after['edges'].values():edge['seam']=True
        fixture.edge_attribute_gate(before,after,[0.,0.,.25],{'10'})
        after['edges']['0']['crease']=0.
        with self.assertRaises(AssertionError):fixture.edge_attribute_gate(before,after,[0.,0.,.25],{'10'})


class VerifierWaitBoundTests(unittest.TestCase):
    def test_response_wait_option_is_positive_finite_and_bounded(self):
        import argparse
        from verify_precise_cutting import response_timeout_seconds
        for value in ('600','3600','7200'):
            self.assertEqual(response_timeout_seconds(value),float(value))
        for value in ('0','-1','nan','inf','7200.1','text'):
            with self.assertRaises(argparse.ArgumentTypeError):response_timeout_seconds(value)


if __name__=='__main__':unittest.main()
