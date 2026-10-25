import copy
import unittest

from authored_path_finishing_oracles import ending_chart_witnesses, independent_ending_target, glb_matches_mesh, independent_junction_target, control_change, independent_polyline_target, paired_quality, shared_boundary_outlet


class FinishingOracleTests(unittest.TestCase):
    def test_control_change_ignores_generated_ids(self):
        first = dict(vertices={'1':[0,0,0], '2':[1,0,0]})
        renamed = dict(vertices={'20':[1,0,0], '30':[0,0,0]})
        with self.assertRaises(AssertionError):
            control_change(first,renamed)
        renamed['vertices']['30'][2] = .25
        self.assertEqual(control_change(first,renamed)['added_positions'],1)

    def test_quality_requires_frozen_regions_and_keeps_regressions(self):
        before = dict(regions=[dict(region=dict(name='fixed',x_min=0), metrics=dict(samples=289,height_error_rms=2.,normal_error_max_degrees=3.))])
        after = copy.deepcopy(before)
        after['regions'][0]['metrics'].update(height_error_rms=1.,normal_error_max_degrees=4.)
        report = paired_quality(before,after)[0]
        self.assertEqual(report['after_minus_before']['height_error_rms'],-1)
        self.assertEqual(report['increased_metrics'],['normal_error_max_degrees'])
        after['regions'][0]['region']['x_min'] = .1
        with self.assertRaises(AssertionError):
            paired_quality(before,after)

    def test_independent_section_target_lifts_and_inverts_normal_offset(self):
        lift = lambda q,d: [q[0]+d*.6,q[1],2*q[0]+d*.8]
        target = independent_polyline_target(lift,[0,0],[0,1],1.,.25,1.,.25,.5)
        self.assertAlmostEqual(target(.6,0),.8)
        self.assertAlmostEqual(target(1.5,0),3.)
        self.assertAlmostEqual(target(-2,0),-4.)

    def test_independent_junction_circle_contours_satisfy_authored_profile(self):
        import math
        target = independent_junction_target(lambda q,d:[q[0],q[1],d],[0,0],.5,1.,.5,2.,.25,1.)
        # Mid-wall contour half width .75; its circle center is(-1.25,1.25).
        for angle in (0,-math.pi/4,-math.pi/2):
            x = -1.25+.5*math.cos(angle)
            y = 1.25+.5*math.sin(angle)
            self.assertAlmostEqual(target(x,y),1.)
        self.assertEqual(target(0,0),2.)
        self.assertEqual(target(2,2),0)

    def test_independent_ending_target_solves_nested_ellipse_sections(self):
        params = dict(nodes=[dict(position=[0,0,0]),dict(position=[4,0,0])],
            section=dict(width=1,floor_width=.5,depth=2,floor_collar=.125,shoulder_collar=.25,wall_profile=[dict(offset=.25,depth=1)]),
            paths=[dict(nodes=[0,1],closed=False)])
        end = dict(node=0,style='rounded',length=1.25,tip_width=.75,depth_fraction=.5,segments=2)
        target = independent_ending_target(lambda q,d:[q[0],q[1],d],params,end)
        # Tip floor=.375 and middle=.5625; axial semiaxes add extension=.5.
        self.assertAlmostEqual(target(-.875,0),1)
        self.assertAlmostEqual(target(-1.0625,0),.5)
        self.assertEqual(target(-1.25,0),0)
        self.assertEqual(target(0,0),1)
        self.assertEqual(target(1.25,0),2)
        params['nodes'][1]['depth'] = 4
        variable = independent_ending_target(lambda q,d:[q[0],q[1],d],params,end)
        self.assertEqual(variable(1.25,0),2.625)
        centers,_,_ = ending_chart_witnesses(params,end)
        self.assertEqual(centers[-1],([1.25,0.],2.625))

    def test_ending_targets_preserve_root_and_distinguish_fade_styles(self):
        params = dict(nodes=[dict(position=[0,0,0]),dict(position=[4,0,0])],
                      section=dict(width=1,floor_width=.5,depth=-2,floor_collar=.125,shoulder_collar=.25,wall_profile=[dict(offset=.25,depth=-1)]),
                      paths=[dict(nodes=[0,1],closed=False)])
        ending = dict(node=0,style='rounded',length=1,tip_width=.5,depth_fraction=.25,segments=2)
        centers,tips,report = ending_chart_witnesses(params,ending)
        self.assertEqual(centers[0],([0.,0.],-.5))
        self.assertEqual(centers[-1],([1.,0.],-2.))
        self.assertEqual(centers[2],([.5,0.],-1.25))
        self.assertAlmostEqual(tips[7][0][0],-.75)
        self.assertEqual(tips[6][0][1],.1875)
        for band,offset in zip(report['cap_band_dimensions'],range(0,len(tips),5)):
            for point,_ in tips[offset:offset+5]:
                self.assertAlmostEqual((point[0]/band['longitudinal_semiaxis'])**2+(point[1]/band['half_width'])**2,1.)
        ending['style'] = 'tapered'
        _,tips,_ = ending_chart_witnesses(params,ending)
        self.assertAlmostEqual(tips[7][0][0],-.75)
        ending['segments'] = 3
        tapered,_,_ = ending_chart_witnesses(params,ending)
        ending['style'] = 'rounded'
        rounded,_,_ = ending_chart_witnesses(params,ending)
        self.assertNotEqual(tapered[1][1],rounded[1][1])
        self.assertEqual(tapered[-1],rounded[-1])

    def boundary_fixture(self):
        return dict(vertices={'1':[0,0,0],'2':[1,0,0],'3':[1,1,0],'4':[0,1,0]},
                    edges={'5':dict(vertices=[1,2]),'6':dict(vertices=[2,3]),'7':dict(vertices=[3,4]),'8':dict(vertices=[4,1])},
                    faces={'9':dict(vertices=[1,2,3,4])})

    def test_glb_geometry_check_catches_same_count_wrong_parameter_export(self):
        import json
        import struct
        mesh = self.boundary_fixture()
        points = [mesh['vertices'][str(i)] for i in (1,2,3,1,3,4)]
        binary = b''.join(struct.pack('<3f',*p) for p in points)
        document = dict(meshes=[dict(primitives=[dict(attributes=dict(POSITION=0),mode=4)])],
            accessors=[dict(bufferView=0,componentType=5126,count=6,type='VEC3')],
            bufferViews=[dict(buffer=0,byteOffset=0,byteLength=len(binary))])
        encoded = json.dumps(document).encode()
        encoded += b' '*((-len(encoded))%4)
        body = struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary
        data = struct.pack('<4sII',b'glTF',2,12+len(body))+body
        self.assertEqual(glb_matches_mesh(data,mesh)['triangles'],2)
        mesh['vertices']['2'][2] = .5
        with self.assertRaises(AssertionError):
            glb_matches_mesh(data,mesh)

    def test_outlet_requires_actual_boundary_and_unique_vertex(self):
        mesh = self.boundary_fixture()
        self.assertEqual(shared_boundary_outlet(mesh,['1','2'],['5'])['one_sided_mouth_edges'],1)
        mesh['vertices']['10'] = [0,0,0]
        with self.assertRaises(AssertionError):
            shared_boundary_outlet(mesh,['1','2'],['5'])

    def test_outlet_rejects_interior_overlay_edge(self):
        mesh = self.boundary_fixture()
        mesh['faces']['10'] = dict(vertices=[2,1,4,3])
        with self.assertRaises(AssertionError):
            shared_boundary_outlet(mesh,['1','2'],['5'])


if __name__ == '__main__':
    unittest.main()
