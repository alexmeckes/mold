"""Focused bounded GLB tests; generated fixtures are not benchmark graders."""
import copy
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_glb_check import check_glb, GlbCheckError

sys.path.insert(0, str(Path(__file__).resolve().parent / "oracles"))


def fixture():
    # Strided positions with a prefix, indexed triangle, deliberately broad bounds.
    binary = b'HEAD'+b''.join(struct.pack('<4f',*p,99) for p in [(0,0,0),(1,0,0),(0,1,0)])+struct.pack('<3H',0,1,2)
    doc = {'asset':{'version':'2.0'},'buffers':[{'byteLength':len(binary)}],
           'bufferViews':[{'buffer':0,'byteOffset':4,'byteLength':48,'byteStride':16},
                          {'buffer':0,'byteOffset':52,'byteLength':6}],
           'accessors':[{'bufferView':0,'componentType':5126,'count':3,'type':'VEC3','min':[0,0,0],'max':[1,1,0]},
                        {'bufferView':1,'componentType':5123,'count':3,'type':'SCALAR'}],
           'meshes':[{'name':'piece','primitives':[{'attributes':{'POSITION':0},'indices':1}]}],
           'nodes':[{'name':'part','mesh':0}], 'scenes':[{'nodes':[0]}],'scene':0}
    return doc,binary


def encode(doc,binary):
    text=json.dumps(doc,separators=(',',':')).encode(); text+=b' '*((-len(text))%4)
    binary+=b'\0'*((-len(binary))%4)
    chunks=struct.pack('<II',len(text),0x4e4f534a)+text+struct.pack('<II',len(binary),0x004e4942)+binary
    return struct.pack('<III',0x46546c67,2,12+len(chunks))+chunks


class GlbTests(unittest.TestCase):
    def audit(self,doc,binary):
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/'mesh.glb'; path.write_bytes(encode(doc,binary))
            return check_glb(path)

    def test_indexed_strided_native_coordinates(self):
        d,b=fixture(); r=self.audit(d,b)
        self.assertTrue(r['ok']); self.assertEqual(r['bounds'],{'min':[0,0,0],'max':[1,0,1]})
        self.assertEqual(r['instances'][0]['counts']['boundary_edges'],3)
        self.assertFalse(r['instances'][0]['counts']['closed_outward'])

    def test_unindexed(self):
        d,b=fixture(); del d['meshes'][0]['primitives'][0]['indices']
        self.assertEqual(self.audit(d,b)['counts']['drawn_triangles'],1)

    def test_hierarchy_rotation_scale_repeated_mesh(self):
        d,b=fixture()
        d['nodes']=[{'children':[1,2],'translation':[2,3,4],'rotation':[0,0,1,0]},
                    {'mesh':0,'name':'one','scale':[2,1,1]},
                    {'mesh':0,'name':'two','translation':[10,0,0]}]
        r=self.audit(d,b)
        self.assertEqual(r['counts']['instances'],2)
        self.assertEqual(r['instances'][0]['bounds'],{'min':[0,-4,2],'max':[2,-4,3]})
        self.assertEqual(r['instances'][1]['bounds'],{'min':[-9,-4,2],'max':[-8,-4,3]})

    def test_matrix(self):
        d,b=fixture(); d['nodes'][0]['matrix']=[1,0,0,0, 0,1,0,0, 0,0,1,0, 2,3,4,1]
        self.assertEqual(self.audit(d,b)['bounds'],{'min':[2,-4,3],'max':[3,-4,4]})

    def test_bad_transforms(self):
        for change in [{'rotation':[0,0,0,0]},{'scale':[1,0,1]},
                       {'matrix':[1]*16},{'translation':[float('inf'),0,0]},
                       {'matrix':[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],'scale':[1,1,1]}]:
            d,b=fixture(); d['nodes'][0].update(change)
            with self.assertRaises(GlbCheckError): self.audit(d,b)

    def test_malformed_unsupported(self):
        mutations=[lambda d:d.update(asset=[]), lambda d:d.update(extensionsUsed=['x']),
                   lambda d:d['buffers'][0].update(uri='other.bin'),
                   lambda d:d['accessors'][0].update(sparse={}),
                   lambda d:d['bufferViews'][0].update(byteLength=1),
                   lambda d:d['nodes'][0].update(children=[0]),
                   lambda d:d['nodes'][0].update(mesh=10),
                   lambda d:d['accessors'][0].update(max=[0,0,0]),
                   lambda d:d['meshes'][0]['primitives'][0].update(mode=5)]
        for mutate in mutations:
            d,b=fixture(); mutate(d)
            with self.assertRaises(GlbCheckError): self.audit(d,b)
        d,b=fixture(); b=b[:-2]+struct.pack('<H',99)
        with self.assertRaises(GlbCheckError): self.audit(d,b)

    def test_many_disconnected_triangles(self):
        from python_export_checks.mesh_glb_check import _topology
        triangles=[((i*2.,0.,0.),(i*2.+1,0.,0.),(i*2.,1.,0.)) for i in range(4096)]
        report=_topology(triangles)
        self.assertEqual(report['components'],4096)
        self.assertEqual(report['boundary_edges'],4096*3)
        self.assertEqual(report['nonmanifold_vertices'],0)

    def test_native_retained_export(self):
        root=Path(__file__).resolve().parents[1]
        path=root/'artifacts/profile-transition-controls/reference/flat_cage/model.glb'
        if not path.exists(): self.skipTest('retained native GLB unavailable')
        r=check_glb(path)
        self.assertGreater(r['counts']['drawn_triangles'],0)
        self.assertEqual(r['coordinate_system'],'native_z_up_metres')

    def test_closed_components_and_reflection(self):
        # Two tetrahedra with independent exact per-corner duplicates.
        vertices=[(0,0,0),(1,0,0),(0,1,0),(0,0,1)]
        faces=[(0,2,1),(0,1,3),(1,2,3),(2,0,3)]
        points=[vertices[i] for t in faces for i in t]
        d,b=fixture(); b=b''.join(struct.pack('<3f',*p) for p in points)
        d['buffers']=[{'byteLength':len(b)}]; d['bufferViews']=[{'buffer':0,'byteLength':len(b)}]
        d['accessors']=[{'bufferView':0,'componentType':5126,'count':12,'type':'VEC3'}]
        del d['meshes'][0]['primitives'][0]['indices']
        r=self.audit(d,b); c=r['instances'][0]['counts']
        self.assertTrue(c['closed_outward']); self.assertAlmostEqual(c['signed_volume'],1/6)
        self.assertEqual(c['position_vertices'],4)
        d['nodes'][0]['scale']=[-1,1,1]
        reflected = self.audit(d,b)['instances'][0]['counts']
        self.assertTrue(reflected['closed_outward'])
        self.assertAlmostEqual(reflected['signed_volume'],1/6)
        # Negative determinant inherited from a parent changes front face once.
        d['nodes']=[{'scale':[-1,1,1],'children':[1]},{'name':'part','mesh':0}]
        self.assertTrue(self.audit(d,b)['instances'][0]['counts']['closed_outward'])
        # A second reflection restores positive global determinant.
        d['nodes'][1]['scale']=[-1,1,1]
        self.assertTrue(self.audit(d,b)['instances'][0]['counts']['closed_outward'])
        # Reversing the actual source winding remains inward with either parity.
        reversed_points=[p for i in range(0,12,3) for p in (points[i],points[i+2],points[i+1])]
        reversed_binary=b''.join(struct.pack('<3f',*p) for p in reversed_points)
        self.assertFalse(self.audit(d,reversed_binary)['instances'][0]['counts']['closed_outward'])
        d['nodes'][1].pop('scale')
        self.assertFalse(self.audit(d,reversed_binary)['instances'][0]['counts']['closed_outward'])
        d['nodes']=[{'name':'part','mesh':0}]
        # Add a separate larger positive tetrahedron plus the reversed original.
        points2=[(10+2*p[0],2*p[1],2*p[2]) for p in points]
        points=[p for i in range(0,12,3) for p in (points[i],points[i+2],points[i+1])]+points2
        b=b''.join(struct.pack('<3f',*p) for p in points)
        d['buffers'][0]['byteLength']=len(b); d['bufferViews'][0]['byteLength']=len(b); d['accessors'][0]['count']=24
        c=self.audit(d,b)['instances'][0]['counts']
        self.assertGreater(c['signed_volume'],0); self.assertEqual(c['components'],2); self.assertFalse(c['closed_outward'])

if __name__=='__main__': unittest.main()
