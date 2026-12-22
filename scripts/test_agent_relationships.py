"""Exercise public relationship helpers through regenerated native documents."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh import Circle, Layout, Parameter, ProgramDocument, build_assembly, extrude, revise_assembly
from mold._legacy.mesh_kernel import Client

BINARY = Path(os.environ.get("MESH_CLI", ROOT/"target/release/mesh-cli")).resolve()


class Relationships(unittest.TestCase):
    def setUp(self):
        local = ROOT/"artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        tmp = tempfile.TemporaryDirectory(dir=local)
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)

    def test_concentric_edited_after_native_reopen(self):
        outside = Circle(2, center=(Parameter("offset", 1, -4, 4), 0), segments=12)
        sleeve = extrude(outside, 1, holes={"bore": outside.concentric(1)})
        path = self.folder/"sleeve.native.json"
        with Client(BINARY, reference=True) as client:
            doc = ProgramDocument(client)
            doc.build(sleeve)
            doc.save(path)
        with Client(BINARY, reference=True) as client:
            doc = ProgramDocument(client)
            doc.load(path)
            doc.set_parameters(offset=-2)
            vertices = client.call({"command":"get_mesh"})["mesh"]["vertices"]
            radii = [round(((p[0]+2)**2 + p[1]**2)**.5, 5) for p in vertices.values()]
            self.assertEqual(sorted(radii), [1]*24+[2]*24)

    def test_attachment_after_native_reopen(self):
        layout = Layout()
        width = layout.parameter("width", 4, min=2, max=8)
        layout.box("case", lo=(0, 0, 0), hi=(width, 2, 1))
        layout.flush_box("lid", against="case", face="+z", size=(width, 2, .125))
        layout.flush_box("handle", against="lid", face="+z", size=(1, .25, .25))
        layout.flush_box("socket", against="case", face="-x", size=(.5, 1, .5), gap=.25)
        args = dict(binary=BINARY, reference=True)
        result = build_assembly(layout, out=self.folder/"start", translation_tolerance=0, **args)
        expected = dict(closed_outward=True, tolerance=1e-6, bounds={
            "case":{"min":[0,0,0], "max":[6,2,1]},
            "lid":{"min":[0,0,1], "max":[6,2,1.125]},
            "handle":{"min":[2.5,.875,1.125], "max":[3.5,1.125,1.375]},
            "socket":{"min":[-.75,.5,.25], "max":[-.25,1.5,.75]}})
        revise_assembly(result["paths"]["native"], {"width":6}, expected_parameters={"width":4},
                        out=self.folder/"edit", export_checks=expected, **args)

    def test_invalid_attachment_is_local(self):
        layout = Layout().box("base", lo=(0,0,0), hi=(1,1,1))
        gap = layout.parameter("gap", 0, min=-1, max=1)
        with self.assertRaises(ValueError):
            layout.flush_box("panel", against="base", face="+y", size=(1,1,1), gap=gap)
        layout.flush_box("panel", against="base", face="+y", size=(1,1,1))


if __name__ == "__main__":
    unittest.main()
