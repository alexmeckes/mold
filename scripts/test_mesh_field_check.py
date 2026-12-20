"""Independent finite field-check fixtures; optional native reference integration."""
import copy
import math
import os
from pathlib import Path
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_field import surface_program
from mold._legacy.mesh_field_check import check_field
from mold._legacy.mesh_program import Parameter, ProgramDocument
from mold._legacy.mesh_kernel import Client


def f32(value):
    return struct.unpack("f", struct.pack("f", value))[0]


def fixture(z="u*u+v*v", evaluate=lambda u, v: (u, v, u*u+v*v), *, n=2, flip=False):
    program = surface_program("u", "v", z, u_segments=n, v_segments=n, flip=flip).program()
    vertices, faces, index = {}, [], {}
    for j in range(n+1):
        for i in range(n+1):
            # Deliberately sparse, large u64 IDs and reordered dictionaries/arrays.
            identity = 2**60 + 17*(j*(n+1)+i+1)
            index[i, j] = identity
            vertices[str(identity)] = [f32(x) for x in evaluate(i/n, j/n)]
    for j in range(n):
        for i in range(n):
            a, b, c, d = (i, j), (i+1, j), (i+1, j+1), (i, j+1)
            for triangle in ((a, b, c), (a, c, d)):
                if flip:
                    triangle = triangle[0], triangle[2], triangle[1]
                # Rotate each ring: numeric and sequence order are not provenance.
                triangle = triangle[1:]+triangle[:1]
                faces.append({"id": 2**61+19*(len(faces)+1),
                              "vertices": [index[x] for x in triangle],
                              "corner_uvs": [[f32(x/n) for x in ij] for ij in triangle],
                              "hole_starts": [], "material": 0})
    snapshot = {"program": program,
                "mesh": {"vertices": len(vertices), "faces": len(faces), "triangles": len(faces),
                         "vertex_details": dict(reversed(list(vertices.items()))), "face_details": faces[::-1]},
                "outputs": {}}
    for role, kind, ids in (("faces", "face", [f["id"] for f in faces]),
                            ("surface", "face", [f["id"] for f in faces]),
                            ("vertices.samples", "vertex", list(index.values()))):
        snapshot["outputs"]["surface."+role] = {"entities": [{"kind": kind, "id": x} for x in ids[::-1]]}
    return snapshot


class FieldCheckTests(unittest.TestCase):
    def test_nonlinear_correspondence_and_oriented_normals(self):
        result = check_field(fixture(), max_error=.126)
        self.assertAlmostEqual(result["max_error"], .125)
        self.assertEqual(result["probes"], 56)
        self.assertGreater(result["oriented_unit_normals"]["min"][2], 0)
        with self.assertRaisesRegex(ValueError, "exceeds max_error"):
            check_field(fixture(), max_error=.12)
        flipped = check_field(fixture(flip=True))
        self.assertLess(flipped["oriented_unit_normals"]["max"][2], 0)

    def test_linear_field_and_stored_named_parameter(self):
        snapshot = fixture("u+2*v", lambda u, v: (u, v, u+2*v))
        self.assertLess(check_field(snapshot)["max_error"], 1e-14)
        program = surface_program("u", "v", "rise*(u+2*v)", u_segments=2, v_segments=2,
                                  parameters=[Parameter("rise", 1, .5, 2)]).program()
        snapshot["program"] = program
        self.assertLess(check_field(snapshot)["max_error"], 1e-14)
        # Current parameter values, rather than stale authored source strings, drive the check.
        program["parameters"]["rise"]["value"] = 2
        self.assertGreater(check_field(snapshot)["max_error"], 2.9)
        program["parameters"]["rise"]["value"] = 1
        scalar = program["steps"][0]["action"]["params"]["position"][2]["left"]["value"]
        scalar.update(scale=.5, offset=.5)
        self.assertLess(check_field(snapshot)["max_error"], 1e-14)

    def test_non_dyadic_stations_preserve_authored_domain(self):
        snapshot = fixture("300000*u", lambda u, v: (u, v, 300000*u), n=3)
        # z at 1/3 is exactly 100000. Restoring f32 UV as the domain would
        # introduce ~.003 error despite the authored linear z field.
        self.assertLess(check_field(snapshot)["max_error"], 4e-8)

    def test_checks_xyz_not_only_height(self):
        snapshot = fixture("0", lambda u, v: (u, v, 0))
        key = next(iter(snapshot["mesh"]["vertex_details"]))
        snapshot["mesh"]["vertex_details"][key][0] += .25
        self.assertAlmostEqual(check_field(snapshot)["max_error"], .25)
        with self.assertRaisesRegex(ValueError, "exceeds max_error"):
            check_field(snapshot, max_error=.1)

    def test_large_finite_error_keeps_summary_finite(self):
        snapshot = fixture("0", lambda u, v: (u, v, 0))
        params = snapshot["program"]["steps"][0]["action"]["params"]
        params["coordinate_bound"] = 1e308
        params["position"][2] = {"op": "scalar", "value": 1e308}
        result = check_field(snapshot)
        self.assertEqual(result["max_error"], 1e308)
        self.assertTrue(math.isfinite(result["rms_error"]))

    def test_uv_associations_are_required(self):
        for corruption in ("perturb", "swap", "duplicate", "extra_vertex", "output", "missing_uv"):
            snapshot = fixture()
            face = snapshot["mesh"]["face_details"][0]
            if corruption == "perturb":
                face["corner_uvs"][0][0] += .01
            elif corruption == "swap":
                face["corner_uvs"][0], face["corner_uvs"][1] = face["corner_uvs"][1], face["corner_uvs"][0]
            elif corruption == "duplicate":
                snapshot["mesh"]["face_details"][1] = copy.deepcopy(face)
            elif corruption == "extra_vertex":
                snapshot["mesh"]["vertex_details"]["999"] = [0, 0, 0]
            elif corruption == "output":
                snapshot["outputs"]["surface.faces"]["entities"][0]["id"] = 999
            else:
                del face["corner_uvs"]
            with self.subTest(corruption=corruption), self.assertRaises(ValueError):
                check_field(snapshot)

    def test_invalid_programs_and_inputs(self):
        mutations = [lambda s: s.update(program=None),
                     lambda s: s["program"]["steps"].append(copy.deepcopy(s["program"]["steps"][0])),
                     lambda s: s["program"]["steps"][0]["action"].update(kind="primitive"),
                     lambda s: s["program"]["steps"][0]["action"]["params"]["u"].update(range=[1, 0]),
                     lambda s: s["program"]["steps"][0]["action"]["params"]["position"].__setitem__(0, {"op": "python", "code": "1"}),
                     lambda s: s["mesh"]["vertex_details"].__setitem__(next(iter(s["mesh"]["vertex_details"])), [float("nan"), 0, 0])]
        for mutate in mutations:
            snapshot = fixture()
            mutate(snapshot)
            with self.assertRaises(ValueError):
                check_field(snapshot)
        for limit in (-1, float("inf"), float("nan"), True):
            with self.subTest(limit=limit), self.assertRaises(ValueError):
                check_field(fixture(), max_error=limit)
        singular = fixture("1/(u-.5)")
        with self.assertRaisesRegex(ValueError, "division by zero"):
            check_field(singular)
        overflow = fixture("exp(1000)")
        with self.assertRaisesRegex(ValueError, "nonfinite"):
            check_field(overflow)

    def test_limits_reject_without_coarser_fallback(self):
        snapshot = fixture()
        params = snapshot["program"]["steps"][0]["action"]["params"]
        expr = {"op": "u"}
        for _ in range(33):
            expr = {"op": "sin", "arg": expr}
        params["position"][0] = expr
        with self.assertRaisesRegex(ValueError, "node/depth"):
            check_field(snapshot)
        snapshot = fixture()
        params = snapshot["program"]["steps"][0]["action"]["params"]
        params["u"]["segments"] = params["v"]["segments"] = 256
        with self.assertRaisesRegex(ValueError, "sample/work"):
            check_field(snapshot)
        snapshot = fixture()
        params = snapshot["program"]["steps"][0]["action"]["params"]
        # 126-node vector, native work <2M, seven probes per face >16M.
        expr = {"op": "u"}
        for _ in range(6):
            expr = {"op": "add", "left": copy.deepcopy(expr), "right": copy.deepcopy(expr)}
        params["position"][0] = expr
        params["u"]["segments"] = params["v"]["segments"] = 120
        with self.assertRaisesRegex(ValueError, "no coarser fallback"):
            check_field(snapshot)

    @unittest.skipUnless(os.environ.get("MESH_TEST_BINARY"), "set MESH_TEST_BINARY for native integration")
    def test_native_reference_nonunit_domain_periodic_and_revision(self):
        with Client(Path(os.environ["MESH_TEST_BINARY"]).resolve(), reference=True) as client:
            document = ProgramDocument(client)
            document.build(surface_program("u", "v", "rise*u*u", u_segments=4, v_segments=2,
                                           u_range=(-1, 1), v_range=(2, 4),
                                           parameters=[Parameter("rise", .25, .1, .5)]))
            first = check_field(document.inspect())
            document.set_parameters(rise=.5)
            second = check_field(document.inspect())
            self.assertAlmostEqual(first["max_error"], .015625)
            self.assertAlmostEqual(second["max_error"], .03125)
        with Client(Path(os.environ["MESH_TEST_BINARY"]).resolve(), reference=True) as client:
            document = ProgramDocument(client)
            document.build(surface_program("cos(u)", "sin(u)", "v", u_segments=12, v_segments=2,
                                           u_range=(0, 2*math.pi), wrap_u=True))
            self.assertLess(check_field(document.inspect())["max_error"], .04)


if __name__ == "__main__":
    unittest.main()
