"""Independent geometry/topology acceptance boundaries; no Blender dependency."""
import copy
import unittest

import blender_composition_compare as composition


def cube():
    vertices=[[-1,-1,-1],[1,-1,-1],[1,1,-1],[-1,1,-1],
              [-1,-1,1],[1,-1,1],[1,1,1],[-1,1,1]]
    rings=[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]
    edges={tuple(sorted((a,b))) for f in rings for a,b in zip(f,f[1:]+f[:1])}
    return dict(vertices=vertices,faces=[dict(vertices=f) for f in rings],
                edges=[dict(vertices=list(e)) for e in sorted(edges)],
                triangles=[t for f in rings for t in [[f[0],f[1],f[2]],[f[0],f[2],f[3]]]])


class CompositionComparisonTests(unittest.TestCase):
    def test_complete_endpoint_distance_is_bidirectional_and_untrimmed(self):
        a=cube(); b=copy.deepcopy(a)
        exact=composition.endpoint_difference(a,b)
        self.assertAlmostEqual(exact['native_to_kernel']['maximum'],0.)
        b['vertices'][0][0]-=.5
        result=composition.endpoint_difference(a,b)
        self.assertGreater(result['kernel_to_native']['maximum'],.49)
        self.assertEqual(result['native']['faces'],6)
        self.assertFalse(result['equivalent'])

    def test_closed_oriented_cube_has_independent_positive_volume_and_euler(self):
        result=composition.topology(cube(),True)
        self.assertEqual(result['signed_volume'],8)
        self.assertEqual(result['euler'],2)
        self.assertEqual(result['boundary_edges'],0)

    def test_single_reversed_face_rejects_even_when_incidence_is_two(self):
        value=cube();value['faces'][0]['vertices'].reverse()
        with self.assertRaisesRegex(AssertionError,'winding'):
            composition.topology(value,True)

    def test_inward_wound_closed_shell_rejects_signed_volume(self):
        value=cube()
        for f in value['faces']:f['vertices'].reverse()
        value['triangles']=[list(reversed(t)) for t in value['triangles']]
        with self.assertRaisesRegex(AssertionError,'volume'):
            composition.topology(value,True)

    def test_boundary_hole_cannot_pass_closed_topology(self):
        value=cube();value['faces'].pop()
        with self.assertRaises(AssertionError):composition.topology(value,True)

    def test_loose_edges_are_rejected(self):
        value=cube();value['edges'].append(dict(vertices=[0,6]))
        with self.assertRaisesRegex(AssertionError,'edge'):
            composition.topology(value,True)

    def test_duplicate_polygon_corner_is_rejected(self):
        value=cube();value['faces'][0]['vertices'][1]=value['faces'][0]['vertices'][0]
        with self.assertRaises(AssertionError):composition.topology(value,True)

    def test_scaled_rotated_fixture_preserves_surface_and_cut_intent(self):
        for scale in [.5,1.,2.]:
            standard=composition.fixture(scale,False)
            rotated=composition.fixture(scale,True)
            self.assertEqual(len(standard['points']),15)
            self.assertEqual(len(standard['faces']),8)
            self.assertEqual(standard['faces'],rotated['faces'])
            self.assertEqual(rotated['points'],[[-y,x,z] for x,y,z in standard['points']])
            self.assertEqual(standard['cut_path'],[[-scale,scale,-scale],[0,scale,0],[scale,scale,-scale]])
            self.assertEqual(rotated['cut_path'],[[-y,x,z] for x,y,z in standard['cut_path']])
            self.assertEqual(rotated['cut_normal'],[-1,0,0])

    def test_geometry_comparison_classifies_uv_and_diagonal_policies(self):
        # Positions and oriented quad incidence can match while UV interpolation
        # and a represented warped quad's derived tessellation differ.
        from test_blender_compare import mesh
        a=mesh();b=copy.deepcopy(a)
        b['faces'][0]['uv0'][0][0]+=.1
        b['triangles']=[[0,1,3],[1,2,3]]
        result=composition.compare(a,b)
        self.assertTrue(result['geometry_and_oriented_polygon_topology_match'])
        self.assertFalse(result['derived_triangle_topology_match'])
        self.assertEqual(result['corner_field_mismatch_faces']['uv0'],1)

    def test_allowed_uv_policy_cannot_hide_color_or_shading_loss(self):
        from test_blender_compare import mesh
        for channel in ['colors', 'smooth', 'material']:
            result=composition.compare(mesh(),mesh())
            result['corner_field_mismatch_faces'][channel]=1
            with self.assertRaises(AssertionError):composition.field_policy('source',result)

    def test_allowed_seams_cannot_hide_unexpected_creases(self):
        from test_blender_compare import mesh
        result=composition.compare(mesh(),mesh())
        result['crease_changes']=[dict(vertices=[0,1],native=0,kernel=.5)]
        with self.assertRaises(AssertionError):composition.field_policy('source',result)

    def test_stage_uv_policy_is_exact_and_absence_is_explicit(self):
        from test_blender_compare import mesh
        result=composition.compare(mesh(),mesh())
        composition.field_policy('source',result)
        with self.assertRaises(AssertionError):composition.field_policy('shell',result)

    def test_nonfinite_coordinate_and_disconnected_components_reject(self):
        value=cube();value['vertices'][0][0]=float('nan')
        with self.assertRaisesRegex(AssertionError,'nonfinite'):composition.topology(value,True)
        value=cube();other=cube();offset=len(value['vertices'])
        value['vertices'] += [[x+4,y,z] for x,y,z in other['vertices']]
        value['faces'] += [dict(vertices=[v+offset for v in f['vertices']]) for f in other['faces']]
        value['edges'] += [dict(vertices=[v+offset for v in e['vertices']]) for e in other['edges']]
        value['triangles'] += [[v+offset for v in t] for t in other['triangles']]
        with self.assertRaisesRegex(AssertionError,'disconnected'):composition.topology(value,True)

    def test_raw_backend_parity_rejects_metadata_only_changes(self):
        import json
        from pathlib import Path
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            reference,gpu=Path(temp)/'reference',Path(temp)/'gpu'
            reference.mkdir();gpu.mkdir()
            for stage in composition.STAGES+['bevel_full']:
                for folder in [reference,gpu]:(folder/(stage+'.mesh.json')).write_text(json.dumps(dict(next_id=3,vertices={})))
            self.assertEqual(composition.raw_mesh_equality(reference,gpu),7)
            (gpu/'source.mesh.json').write_text(json.dumps(dict(next_id=4,vertices={})))
            with self.assertRaisesRegex(AssertionError,'raw PolyMesh mismatch'):composition.raw_mesh_equality(reference,gpu)


if __name__=='__main__':unittest.main()
