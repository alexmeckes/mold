"""Engine-free frozen-source and represented-connection oracle calibrations."""
import copy
import math
import json
import unittest

import precise_connection_intake as fixture
from test_precise_constructors import strip_mesh
from verify_planar_offset_modeling import audit
from verify_precise_connections import native_footprint


def record(points,uv=None):
    uv=uv or [[0.,0.],[1.,0.],[0.,1.]]
    return dict(owner='unused',points=points,uv0=uv,material=3,shading='flat',
        channels=dict(uv1=uv,colors=[[.25,.5,.75,1.]]*3))


class PreciseConnectionsOracleTests(unittest.TestCase):
    def test_native_footprint_preserves_numeric_and_string_tokens(self):
        value=dict(text='commas, brackets[] {} colon: quote" slash\\ snowman☃',
                   empty=[{},[]],nested=[dict(number=1.2345678901234567),[1e-100,-0.0]])
        compact=json.dumps(value,ensure_ascii=False,separators=(',',':')).encode()
        pretty=json.dumps(value,ensure_ascii=False,indent=2).encode()
        for data,encoding in ((compact,'compact'),(pretty,'pretty')):
            result=native_footprint(data)
            self.assertEqual(result['compact_bytes'],len(compact))
            self.assertEqual(result['pretty_bytes'],len(pretty))
            self.assertEqual(result['json_encoding'],encoding)

    def test_original_sources_and_entire_parameter_cycle_are_frozen(self):
        controls=fixture.frozen_original()
        self.assertEqual(controls['interface_gap'],.125)
        for changed in (False,True):
            old={f['name']:f for f in fixture.original.features('intake',changed)}
            features=fixture.features('intake',changed)
            current={f['name']:f for f in features}
            self.assertEqual(len(features),11)
            for name,definition in old.items():self.assertEqual(current[name],definition)
            names=[f['name'] for f in features]
            self.assertLess(names.index('outlet_join'),names.index('rail'))
            edits=fixture.commands('intake',changed)[0]['action']['edits']
            self.assertEqual(edits[:-1],fixture.original.commands('intake',changed)[0]['action']['edits'])
            self.assertEqual(edits[-1]['params']['count'],24 if changed else 16)
            self.assertEqual(fixture.original.parameters(changed)['collar']['segments'],24 if changed else 16)
            self.assertEqual(len(fixture.original.sources()['elbow']['outer']),8)

    def test_cardinal_anchors_are_exact_original_retained_coordinates(self):
        for changed in (False,True):
            source=fixture.retained_original(changed)['mesh']['vertices'].values()
            points={tuple(fixture.float_bits(p,64)) for p in source}
            for anchors in fixture.ANCHORS.values():
                for anchor in anchors:self.assertIn(tuple(fixture.float_bits(anchor,64)),points)

    def test_subdivision_preserves_physical_corners_and_chords(self):
        source=fixture.original.circle(1.)
        for count in (16,24):
            points=fixture.subdivide(source,count);factor=count//8
            self.assertEqual(points[::factor],source)
            for index,p in enumerate(points):
                a,b=source[index//factor],source[(index//factor+1)%8]
                t=(index%factor)/factor
                self.assertEqual(p,[a[k]+(b[k]-a[k])*t for k in range(2)])
            self.assertLess(math.hypot(*points[1]),1.,'resampling must not project to the circle')

    def test_closed_connector_integrals_match_independently_capped_meshes(self):
        for changed in (False,True):
            expected=fixture.expected('intake',changed)
            self.assertEqual(len(expected['points']),280 if changed else 232)
            self.assertEqual(expected['components'],3)
            self.assertEqual(expected['euler'],0)
            source=sum(v for _,v,_ in fixture.original.expected('intake',changed).values())
            extra=0.
            for name,rows in fixture.connectors(changed).items():
                mesh=strip_mesh(rows);measured=audit(mesh)
                volume=fixture.original.row_volume(rows,[len(rows[0])//2]*2)
                self.assertEqual(measured['boundary_edges'],0)
                self.assertAlmostEqual(measured['signed_volume'],volume,places=13)
                self.assertGreater(volume,0.)
                extra+=volume
            self.assertAlmostEqual(expected['volume'],source+extra,places=13)

    def test_small_controls_cover_all_five_families_without_changing_sources(self):
        operations=set()
        for case in fixture.CASES:
            for changed in (False,True):
                features=fixture.features(case,changed)
                operations.update(f['operation']['operation'] for f in features)
                current={f['name']:f for f in features}
                baseline={f['name']:f for f in fixture.features(case)}
                for name,f in current.items():
                    for field in ('source','profile'):
                        self.assertEqual(f['operation'].get(field),baseline[name]['operation'].get(field))
        self.assertTrue({'open_boundary','cap_boundary','resample_boundary','bridge_loops','stitch_loops'}<=operations)
        for changed in (False,True):
            stitch=fixture.features('stitch',changed)
            self.assertEqual(stitch[2]['operation']['params']['placement'],'midpoint')
            self.assertEqual(stitch[0]['operation']['params']['path'][-1][2],1.03125 if changed else 1.)
            self.assertEqual(fixture.expected('stitch',changed)['volume'],8.5)
            self.assertEqual(fixture.expected('resample-bridge',changed)['volume'],6.75)

    def test_source_coverage_preserves_area_winding_and_corner_charts(self):
        parent=record([[0.,0.,0.],[2.,0.,0.],[2.,1.,1.]])
        a,m,b,c=parent['points'][0],[1.,0.,0.],parent['points'][1],parent['points'][2]
        children=[record([a,m,c],[[0.,0.],[.5,0.],[0.,1.]]),
                  record([m,b,c],[[.5,0.],[1.,0.],[0.,1.]])]
        report=fixture.surface_coverage(children,[parent])
        self.assertLess(report['maximum_area_error'],1e-14)
        for damage in ('position','winding','uv','missing'):
            altered=copy.deepcopy(children)
            if damage=='position':altered[0]['points'][1][2]+=.001
            elif damage=='winding':altered[0]['points'].reverse()
            elif damage=='uv':altered[0]['uv0'][1][0]+=.01
            else:altered.pop()
            with self.assertRaises(AssertionError):fixture.surface_coverage(altered,[parent])

    def test_crossing_a_warped_source_diagonal_is_detected(self):
        points=[[0.,0.,0.],[2.,0.,0.],[2.,1.,1.],[0.,1.,0.]]
        uv=[[0.,0.],[1.,0.],[1.,1.],[0.,1.]]
        parents=[record([points[i] for i in tri],[uv[i] for i in tri]) for tri in ((0,1,2),(0,2,3))]
        wrong=[record([points[i] for i in tri],[uv[i] for i in tri]) for tri in ((0,1,3),(1,2,3))]
        fixture.surface_coverage(parents,parents)
        with self.assertRaises(AssertionError):fixture.surface_coverage(wrong,parents)


if __name__=='__main__':unittest.main()
