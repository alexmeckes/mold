"""Synthetic independent controls; no submitted artifacts are loaded."""
import importlib.util
import json
from pathlib import Path
import struct
import tempfile
import unittest

import numpy as np

spec = importlib.util.spec_from_file_location("wall_grade",Path(__file__).with_name("grade.py"))
grade = importlib.util.module_from_spec(spec)
spec.loader.exec_module(grade)

# Cube corner bits enumerate X, Y and Z. Outward triangles in authored Z-up.
FACES = np.array([[0,4,6],[0,6,2],[1,3,7],[1,7,5],
                  [0,1,5],[0,5,4],[2,6,7],[2,7,3],
                  [0,2,3],[0,3,1],[4,5,7],[4,7,6]],dtype="<u2")


def fixture(path,stage="initial",mutate=None):
    doc = {"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
           "nodes":[{"children":list(range(1,10)),"translation":[.3,.4,.5]}],
           "meshes":[],"bufferViews":[],"accessors":[],"buffers":[]}
    data = bytearray()
    def accessor(a,kind,component):
        while len(data)%4:
            data.append(0)
        view = len(doc["bufferViews"])
        doc["bufferViews"].append({"buffer":0,"byteOffset":len(data),"byteLength":a.nbytes})
        data.extend(a.tobytes())
        doc["accessors"].append({"bufferView":view,"componentType":component,"count":len(a),"type":kind})
        return len(doc["accessors"])-1
    for i,(lo,hi) in enumerate(grade.targets(stage)):
        points = np.array([[hi[a] if b & (1<<a) else lo[a] for a in range(3)] for b in range(8)])
        faces = FACES.copy()
        if mutate:
            points,faces = mutate(i,points,faces)
        # World glTF coordinates with a parent placement cancelled by each child.
        points = (points[:,[0,2,1]]*[1,1,-1]).astype("<f4")
        pos = accessor(points,"VEC3",5126)
        idx = accessor(faces.reshape(-1,1),"SCALAR",5123)
        doc["meshes"].append({"primitives":[{"attributes":{"POSITION":pos},"indices":idx}]})
        doc["nodes"].append({"mesh":i,"translation":[-.3,-.4,-.5]})
    doc["buffers"] = [{"byteLength":len(data)}]
    raw = json.dumps(doc).encode()
    raw += b" "*((-len(raw))%4)
    data.extend(b"\0"*((-len(data))%4))
    blob = (struct.pack("<4sII",b"glTF",2,12+8+len(raw)+8+len(data))+
            struct.pack("<II",len(raw),0x4e4f534a)+raw+
            struct.pack("<II",len(data),0x004e4942)+data)
    path.write_bytes(blob)


class Controls(unittest.TestCase):
    def run_fixture(self,stage="initial",mutate=None):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/"control.glb"
            fixture(path,stage,mutate)
            return grade.check(path,stage)

    def test_initial_and_revised_transformed_geometry(self):
        for stage in ("initial","revised"):
            report = self.run_fixture(stage)
            self.assertEqual(report["triangles"],108)
            self.assertEqual(report["drawn_pieces"],9)

    def test_open_cap_rejected(self):
        with self.assertRaisesRegex(ValueError,"closed two-manifold"):
            self.run_fixture(mutate=lambda i,v,f:(v,f[:-2] if i==0 else f))

    def test_inward_solid_rejected(self):
        with self.assertRaisesRegex(ValueError,"inward-facing"):
            self.run_fixture(mutate=lambda i,v,f:(v,f[:,::-1] if i==0 else f))

    def test_wrong_position_rejected(self):
        with self.assertRaisesRegex(ValueError,"unexpected position"):
            self.run_fixture(mutate=lambda i,v,f:(v+[.01,0,0] if i==0 else v,f))

    def test_aabb_impostor_rejected(self):
        def dimple(i,v,f):
            if i==0:
                v[0] += [.03,.02,.03]
            return v,f
        with self.assertRaises(ValueError):
            self.run_fixture(mutate=dimple)

    def test_wrong_revision_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/"control.glb"
            fixture(path,"initial")
            with self.assertRaises(ValueError):
                grade.check(path,"revised")


if __name__ == "__main__":
    unittest.main()
