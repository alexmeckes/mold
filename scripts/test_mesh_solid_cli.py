#!/usr/bin/env python3
"""Generic solid CLI integration checks using an existing explicit-reference CLI."""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_solid_cli import main, program_from_spec


def port_plate():
    return {"parameters": {"width": {"value": .14, "min": .12, "max": .18},
                            "wall": {"value": .008, "min": .004, "max": .016}},
            "sketches": {"outline": {"outer": {"kind": "rounded_rectangle",
                "size": [{"parameter": "width"}, .08], "radius": .008},
                "holes": {"port": {"kind": "slot", "length": .04, "width": .012},
                          "mount_left": {"kind": "circle", "radius": .003, "center": [-.05, 0], "segments": 12},
                          "mount_right": {"kind": "circle", "radius": .003, "center": [.05, 0], "segments": 12}}}},
            "solid": {"kind": "extrude", "profile": "outline",
                      "height": {"parameter": "wall", "scale": .5, "offset": .002},
                      "plane": {"kind": "xz", "origin": [0, 0, .04]}}}


def flanged_ring():
    return {"parameters": {"radius": {"value": .03, "min": .025, "max": .035}},
            "sketches": {"radial": {"outer": [[.015, 0], [.04, 0], [.04, .01],
                         [{"parameter": "radius"}, .01], [{"parameter": "radius"}, .05], [.015, .05]]}},
            "solid": {"kind": "revolve", "profile": "radial", "angle_degrees": 270, "segments": 24}}


def rectangular_duct():
    return {"parameters": {"rise": {"value": .08, "min": .06, "max": .12}},
            "sketches": {
                "base": {"outer": {"kind": "rectangle", "size": [.10, .08]},
                         "holes": {"bore": {"kind": "rectangle", "size": [.06, .04]}}},
                "tip": {"outer": {"kind": "rectangle", "size": [.08, .06]},
                        "holes": {"bore": {"kind": "rectangle", "size": [.04, .02]}}}},
            "solid": {"kind": "loft", "sections": [{"profile": "base"},
                      {"profile": "tip", "plane": {"origin": [0, 0, {"parameter": "rise"}]}}]}}


class SpecTests(unittest.TestCase):
    def test_strict_fields_and_unsupported_plane(self):
        for change in (lambda spec: spec.update(units="mm"),
                       lambda spec: spec["solid"].update(heigth=.01),
                       lambda spec: spec["solid"].update(plane={"kind": "frame", "axis_u": [2, 0, 0], "axis_v": [0, 1, 0]})):
            spec = port_plate()
            change(spec)
            with self.assertRaises(ValueError):
                program_from_spec(spec)

    def test_affine_values_and_shape_defaults_remain_native(self):
        native = program_from_spec(port_plate()).program()
        action = native["steps"][-1]["action"]
        self.assertEqual(action["operation"]["height"], {"parameter": "wall", "scale": .5, "offset": .002})
        self.assertEqual(native["steps"][0]["action"]["outer"]["segments"], 4)
        self.assertEqual(native["parameters"]["width"]["value"], .14)


class DrawingRouteTests(unittest.TestCase):
    def invoke(self, arguments):
        with contextlib.redirect_stdout(io.StringIO()) as stdout, contextlib.redirect_stderr(io.StringIO()) as stderr:
            status = main(arguments)
        return status, stdout.getvalue(), stderr.getvalue()

    def test_flat_literal_drawing_and_explicit_bounds_envelope(self):
        drawing = {"kind": "simple_prism", "dimensions": {},
                   "outline": [[0, 0], [2, 0], [2, 1], [1, .5], [0, 1]],
                   "height": .5, "tolerance": 1e-5,
                   "volume_tolerance": 1e-4, "max_triangles": 32}
        with tempfile.TemporaryDirectory() as temp, patch("mold._legacy.mesh_drawing.build_drawing", return_value={"ok": True}) as build:
            spec = Path(temp) / "drawing.json"
            for include_dimensions in (False, True):
                literal = dict(drawing)
                if not include_dimensions:
                    del literal["dimensions"]
                spec.write_text(json.dumps(literal))
                self.assertEqual(self.invoke(["draw", "--spec", str(spec), "--binary", "kernel", "--reference"])[0], 0)
                build.assert_called_with(literal, parameter_bounds={}, binary="kernel", reference=True,
                                         out=Path("."), verify=True, receipt=True)
            drawing["dimensions"] = {"reach": 2}
            bounds = {"reach": {"min": 1, "max": 3}}
            spec.write_text(json.dumps({"drawing": drawing, "parameter_bounds": bounds}))
            self.assertEqual(self.invoke(["draw", "--spec", str(spec)])[0], 0)
            self.assertEqual(build.call_args.args, (drawing,))
            self.assertEqual(build.call_args.kwargs["parameter_bounds"], bounds)
            build.reset_mock()
            spec.write_text(json.dumps(drawing))
            status, _, error = self.invoke(["draw", "--spec", str(spec)])
            self.assertEqual(status, 1)
            self.assertIn("requires explicit", error)
            build.assert_not_called()

    def test_edit_corner_dispatch_and_exact_numeric_guards(self):
        from unittest.mock import Mock
        edit = Mock(return_value={"ok": True})
        module = SimpleNamespace(edit_prism_corner=edit)
        arguments = ["edit-prism-corner", "--source", "source.mesh.json", "--index", "3",
                     "--expect", "1", ".5", "--to", "1", ".75", "--out", "edited",
                     "--binary", "kernel", "--reference"]
        with patch.dict(sys.modules, {"mold._legacy.mesh_prism_edit": module, "mesh_prism_edit": module}):
            self.assertEqual(self.invoke(arguments)[0], 0)
            edit.assert_called_once_with(Path("source.mesh.json"), index=3, expected=[1, .5],
                                         value=[1, .75], binary="kernel", out=Path("edited"), reference=True)
            for option in ("--expect", "--to"):
                for number in ("9007199254740993", "9007199254740993.0", "1e-999", "nan", "inf"):
                    with self.subTest(option=option, number=number):
                        edit.reset_mock()
                        invalid = list(arguments)
                        invalid[invalid.index(option) + 1] = number
                        status, _, error = self.invoke(invalid)
                        self.assertEqual(status, 1)
                        self.assertFalse(json.loads(error)["ok"])
                        edit.assert_not_called()


class IndexedTransformRouteTests(unittest.TestCase):
    invoke = DrawingRouteTests.invoke
    def arguments(self):
        return ["transform-indexed-region", "--source", "source.mesh.json", "--step", "body",
                "--group", "rim", "--where", "z=.5", "--count", "4",
                "--matrix", "[[0,-1,0,1],[1,0,0,-1],[0,0,1,0.25]]", "--tolerance", "1e-6",
                "--binary", "kernel", "--reference", "--require-convex", "--out", "edited"]

    def test_inline_file_and_stdin_dispatch(self):
        expected = [[0.,-1.,0.,1.],[1.,0.,0.,-1.],[0.,0.,1.,.25]]
        with patch("mold._legacy.mesh_cage_edit.transform_indexed_region", create=True,
                   return_value={"ok": True}) as transform, tempfile.TemporaryDirectory() as temp:
            arguments = self.arguments()
            for source in ("inline", "file", "stdin"):
                args = list(arguments)
                if source != "inline":
                    index = args.index("--matrix")
                    contents = args[index + 1]
                    path = Path(temp) / "matrix.json"
                    path.write_text(contents)
                    args[index:index + 2] = ["--matrix-file", str(path) if source == "file" else "-"]
                with patch("sys.stdin", io.StringIO(arguments[arguments.index("--matrix") + 1])):
                    self.assertEqual(self.invoke(args)[0], 0)
                transform.assert_called_with(Path("source.mesh.json"), step="body", group="rim",
                    where={"z": .5}, count=4, matrix=expected, tolerance=1e-6,
                    binary="kernel", reference=True, require_convex=True, out=Path("edited"))

    def test_matrix_and_selector_validation_before_dispatch(self):
        with patch("mold._legacy.mesh_cage_edit.transform_indexed_region", create=True) as transform:
            for matrix in ("[]", "[[1,0,0,0]]", "[[true,0,0,0],[0,1,0,0],[0,0,1,0]]",
                           "[[9007199254740993,0,0,0],[0,1,0,0],[0,0,1,0]]",
                           "[[9007199254740993.0,0,0,0],[0,1,0,0],[0,0,1,0]]",
                           "[[1e-999,0,0,0],[0,1,0,0],[0,0,1,0]]",
                           "[[NaN,0,0,0],[0,1,0,0],[0,0,1,0]]",
                           "[[1e999,0,0,0],[0,1,0,0],[0,0,1,0]]"):
                args = self.arguments()
                args[args.index("--matrix") + 1] = matrix
                self.assertEqual(self.invoke(args)[0], 1, matrix)
                transform.assert_not_called()
            for option, value in (("--count", "0"), ("--where", "x=9007199254740993"),
                                  ("--where", "w=0"), ("--step", " "), ("--tolerance", "-1")):
                args = self.arguments()
                args[args.index(option) + 1] = value
                self.assertEqual(self.invoke(args)[0], 1)
                transform.assert_not_called()
            with self.assertRaises(SystemExit) as error:
                self.invoke(self.arguments() + ["--matrix-file", "matrix.json"])
            self.assertEqual(error.exception.code, 2)
            transform.assert_not_called()

    def test_discovery_exposes_transform(self):
        from mold._legacy.mesh_drawing import describe_drawing
        description = describe_drawing("indexed_cage")
        self.assertIn("transform-indexed-region", description["edit_path"]["literal_coordinates"])
        kinds = {entry["kind"]: entry for entry in describe_drawing()["kinds"]}
        self.assertIn("transform-indexed-region", kinds["indexed_cage"]["edit_commands"])


class NativeCliTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        configured = (
            os.environ.get("MESH_TEST_BINARY")
            or os.environ.get("MOLD_BINARY")
            or os.environ.get("MESH_CLI")
        )
        if configured:
            cls.binary = Path(configured).resolve()
        else:
            names = ("mesh-cli.exe", "mold.exe", "mesh-cli", "mold") if os.name == "nt" else ("mesh-cli", "mold")
            cls.binary = next(
                (ROOT / "target/release" / name for name in names if (ROOT / "target/release" / name).is_file()),
                ROOT / "target/release/mesh-cli",
            )
        if not cls.binary.is_file():
            raise unittest.SkipTest("existing release CLI required; no Rust builds performed")
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True)
        cls.out = Path(tempfile.mkdtemp(prefix="solid-cli-test-", dir=local))
        cls.report = {"binary_sha256": hashlib.sha256(cls.binary.read_bytes()).hexdigest(),
                      "executor": "explicit-reference", "cases": {}}

    @classmethod
    def tearDownClass(cls):
        (cls.out / "summary.json").write_text(json.dumps(cls.report, indent=2) + "\n")
        print("Solid CLI results:", cls.out)

    def run_cli(self, command, *arguments, spec=None, success=True, cwd=ROOT):
        env = dict(os.environ, PYTHONPATH=str(ROOT / "sdk/python"))
        result = subprocess.run([sys.executable, "-m", "mold._legacy.mesh_solid_cli", command,
                                 "--binary", str(self.binary), "--reference", *map(str, arguments)],
                                input=None if spec is None else json.dumps(spec), text=True,
                                cwd=cwd, env=env, capture_output=True, timeout=60)
        self.assertEqual(result.returncode, 0 if success else 1, result.stderr)
        response = json.loads(result.stdout if success else result.stderr)
        self.assertEqual(response["ok"], success)
        return response

    def test_public_inspect_exact_step_and_dimension_target(self):
        import mesh
        from mold._legacy.mesh_kernel import Client
        from mold._legacy.mesh_source_edit import ProgramSourceDocument
        directory = Path(tempfile.mkdtemp(dir=self.out))
        built = mesh.build(mesh.Program().add('body','box',size=[1.,2.,3.]),
                           binary=self.binary,reference=True,out=directory/'build')
        native = Path(built['paths']['native'])
        original = native.read_bytes()
        with Client(self.binary,reference=True) as client:
            document = ProgramSourceDocument(client)
            document.load(native)
            expected = document.inspect_steps('body')
        def invoke(*options):
            return subprocess.run([sys.executable,'-m','mesh','inspect','--source',str(native),
                                   '--binary',str(self.binary),'--reference',*options],
                                  cwd=ROOT/'sdk/python',capture_output=True,text=True,timeout=60)
        plain = invoke()
        self.assertEqual(plain.returncode,0,plain.stderr)
        self.assertNotIn('step',json.loads(plain.stdout))
        detailed = invoke('--step','body','--dimension-target')
        self.assertEqual(detailed.returncode,0,detailed.stderr)
        report = json.loads(detailed.stdout)
        self.assertEqual(report['step'],expected)
        self.assertIn('dimension_target',report)
        for name in ('Body','bod','missing'):
            rejected = invoke('--step',name)
            self.assertEqual(rejected.returncode,1)
            self.assertIn('exactly one top-level step',rejected.stderr)
        self.assertEqual(native.read_bytes(),original)

    def test_one_target_reused_for_build_and_guarded_edit(self):
        directory = Path(tempfile.mkdtemp(dir=self.out))
        target_path = directory / "target.json"
        target = {"kind": "simple_prism", "height": 1, "dimensions": {"reach": 2},
                  "outline": [[0,0], [{"parameter":"reach"},0], [0,1]],
                  "tolerance": 1e-6, "volume_tolerance": 1e-7, "max_triangles": 8}
        target_path.write_text(json.dumps(target))
        model = {"parameters": {"length": {"min": 1, "max": 4, "value": 2}},
                 "sketches": {"end": {"outer": [[0,0],[{"parameter":"length"},0],[0,1]]}},
                 "solid": {"kind":"extrude", "profile":"end", "height":1}}
        self.run_cli("build", "--dimension-policy", target_path, "--out", directory/"build",
                     "--verify-reopen", spec=model)
        native = directory/"build/native.mesh.json"
        args = ["revise", "--source", native, "--expect", "length=2", "--set", "length=3",
                "--out", directory/"edit", "--dimension-policy", target_path, "--verify-reopen"]
        # Stale independent target must prevent publication.
        self.run_cli(*args, success=False)
        self.assertFalse((directory/"edit/revised.obj").exists())
        report = self.run_cli(*args, "--target", "reach=3")
        self.assertTrue(report["export_checks"]["panels"]["ok"])
        self.assertTrue(report["verification"]["submitted_export_from_second_fresh_process"])
        self.assertEqual(json.loads(target_path.read_bytes()), target)

    def assert_pair(self, directory, native="native.mesh.json", obj="model.obj"):
        self.assertTrue((directory / native).is_file())
        vertices, faces = [], []
        for line in (directory / obj).read_text().splitlines():
            if line.startswith("v "):
                vertices.append(list(map(float, line.split()[1:])))
            if line.startswith("f "):
                faces.append(line.split()[1:])
        self.assertTrue(vertices)
        self.assertTrue(faces)
        self.assertTrue(all(len(face) == 3 for face in faces))
        self.assertFalse(any(path.name.startswith(".mesh-") for path in directory.iterdir()))
        return vertices

    def test_three_generic_constructors_and_reopen_verification(self):
        for name, spec, euler in (("port_plate", port_plate(), -4), ("flanged_ring", flanged_ring(), 2),
                                  ("rectangular_duct", rectangular_duct(), 0)):
            with self.subTest(name=name):
                directory = self.out / name
                directory.mkdir()
                (directory / "notes.txt").write_text("unrelated task notes\n")
                # A file path and stdin are both supported; --out . preserves task-folder content.
                if name == "port_plate":
                    spec_path = directory / "input.json"
                    spec_path.write_text(json.dumps(spec))
                    result = self.run_cli("build", "--spec", spec_path, "--out", ".", "--verify-reopen", "--receipt", cwd=directory)
                    self.assertEqual(json.loads((directory / "original-receipt.json").read_text()), result)
                    spec_path.unlink()
                else:
                    result = self.run_cli("build", "--out", directory, "--verify-reopen", spec=spec)
                self.assertEqual(result["backend"], "explicit-reference")
                self.assertTrue(result["verification"]["reproducible_export_bytes"])
                self.assertEqual(result["mesh"]["boundary_edges"], 0)
                self.assertEqual(result["mesh"]["boundary_loop_count"], 0)
                self.assertEqual(result["mesh"]["euler_characteristic"], euler)
                self.assertEqual((directory / "notes.txt").read_text(), "unrelated task notes\n")
                self.assert_pair(directory)
                self.report["cases"][name] = result

        directory = self.out / "port_plate"
        source = directory / "native.mesh.json"
        original = source.read_bytes()
        inspected = self.run_cli("inspect", "--source", source)
        self.assertEqual(inspected["parameters"]["width"]["value"], .14)
        # Input JSON has been deleted: this revises only the original saved native.
        revised = self.run_cli("revise", "--source", source, "--expect", "width", ".14", "--expect", "wall=.008",
                               "--set", "width", ".16", "--set", "wall=.012",
                               "--out", directory, "--verify-reopen", "--receipt")
        self.assertEqual(json.loads((directory / "revised-receipt.json").read_text()), revised)
        self.assertEqual(source.read_bytes(), original)
        self.assertEqual(revised["document_id"], inspected["document_id"])
        self.assertGreater(revised["revision"], inspected["revision"])
        self.assertEqual(revised["parameters"]["width"]["value"], .16)
        points = self.assert_pair(directory, "revised-native.mesh.json", "revised.obj")
        self.assertAlmostEqual(max(point[0] for point in points), .08, places=7)
        self.assertAlmostEqual(min(point[1] for point in points), -.008, places=7)
        self.report["cases"]["native_revision"] = revised

    def test_rejection_collision_cleanup_and_scaled_obj(self):
        directory = self.out / "protected"
        directory.mkdir()
        (directory / "notes.txt").write_text("keep")
        (directory / "model.obj").write_text("existing deliverable")
        self.run_cli("build", "--out", directory, spec=port_plate(), success=False)
        self.assertEqual({p.name for p in directory.iterdir()}, {"notes.txt", "model.obj"})
        self.assertEqual((directory / "model.obj").read_text(), "existing deliverable")
        (directory / "model.obj").unlink()

        invalid = flanged_ring()
        invalid["sketches"]["radial"]["outer"][0][0] = -.015
        self.run_cli("build", "--out", directory, spec=invalid, success=False)
        self.assertEqual({p.name for p in directory.iterdir()}, {"notes.txt"})
        self.run_cli("build", "--out", directory, spec=port_plate())
        source = directory / "native.mesh.json"
        original = source.read_bytes()
        mismatch = self.run_cli("revise", "--source", source, "--set", "width=.16",
                                "--expect", "width=.15", "--out", directory, success=False)
        self.assertIn("expected 0.15, actual 0.14", mismatch["error"])
        for invalid in ("9007199254740993", "1e-999", "nan"):
            self.run_cli("revise", "--source", source, "--set", "width=.16",
                         "--expect", "width="+invalid, "--out", directory, success=False)
        self.run_cli("revise", "--source", source, "--set", "width=.5", "--out", directory, success=False)
        self.assertEqual(source.read_bytes(), original)
        self.assertFalse((directory / "revised-native.mesh.json").exists())
        self.assertFalse((directory / "revised.obj").exists())

        scaled = self.out / "scaled"
        spec = {"sketches": {"rectangle": {"outer": {"kind": "rectangle", "size": [100, 50]}}},
                "solid": {"kind": "extrude", "profile": "rectangle", "height": 10}}
        report = self.run_cli("build", "--out", scaled, "--metres-per-model-unit", ".001",
                              "--verify-reopen", spec=spec)
        points = self.assert_pair(scaled)
        self.assertAlmostEqual(max(p[0] for p in points), .05)
        self.assertAlmostEqual(max(p[2] for p in points), .01)
        self.assertEqual(report["mesh"]["bounds"]["max"][0], 50)
        self.assertEqual(report["mesh_units"], {"coordinates": "model_units", "signed_volume": "model_units^3"})
        self.report["cases"]["scaled_obj"] = report
        self.report["cases"]["rejection_safety"] = {"no_clobber": True, "native_bound_rejection": True,
                                                   "original_native_unchanged": True}

    def test_failure_after_save_removes_only_staged_files(self):
        directory = self.out / "export_failure"
        directory.mkdir()
        (directory / "unrelated.txt").write_text("keep")
        spec = self.out / "failure-input.json"
        spec.write_text(json.dumps(port_plate()))
        with patch("mold._legacy.mesh_solid_cli.SolidDocument.export_obj", side_effect=OSError("injected export failure")), \
                contextlib.redirect_stderr(io.StringIO()) as stderr:
            result = main(["build", "--binary", str(self.binary), "--reference", "--spec", str(spec),
                           "--out", str(directory)])
        self.assertEqual(result, 1)
        self.assertIn("injected export failure", stderr.getvalue())
        self.assertEqual({p.name for p in directory.iterdir()}, {"unrelated.txt"})


if __name__ == "__main__":
    unittest.main()
