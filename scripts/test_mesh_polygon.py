#!/usr/bin/env python3
"""Focused polygon mapping checks; uses an existing CLI and never builds Rust."""
import pathlib
import sys
import tempfile
import threading
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_polygon import IndexedMesh, PolygonDocument


FAKE = '''#!/usr/bin/env python3
import json, sys
revision=7
request_count=0
vertex_count=3
for line in sys.stdin:
    request=json.loads(line)
    request_count+=1
    command=request['command']
    if command=='fixture': vertex_count=request['vertices']
    if command=='mutate': revision+=1
    result={'revision':revision,'request':request,'request_count':request_count}
    if command=='inspect':
        ids=[18446744073709551614,9007199254740993,3] if vertex_count==3 else range(vertex_count)
        result['mesh']={'vertices':vertex_count,'vertex_details':{
            str(v):[i, i+0.25, 0] for i,v in enumerate(ids)}}
    if command=='apply':
        revision+=1
        result['current_revision']=revision
    print(json.dumps({'ok':True,'result':result}),flush=True)
'''


class MapVerticesTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.binary = pathlib.Path(self.directory.name) / "fake-kernel"
        self.binary.write_text(FAKE)
        self.binary.chmod(0o755)

    def tearDown(self):
        self.directory.cleanup()

    def test_one_operation_lossless_ids_authored_values_revision_and_goals(self):
        with Client(self.binary) as client:
            authored = 0.12345678901234567
            result = PolygonDocument(client).map_vertices(
                lambda x, y, z: (x, y, authored),
                coordinate_bound=123.5, max_rounding_error=1e-9,
                goals=[{"kind": "fixture"}])
            request = result["request"]
            self.assertEqual(result["request_count"], 2)
            self.assertEqual(request["expected_revision"], 7)
            self.assertTrue(request["request_id"])
            operation, goal = request["commands"]
            self.assertEqual(operation["command"], "operation")
            self.assertEqual(operation["operation"]["kind"], "set_vertex_positions")
            parameters = operation["operation"]["parameters"]
            self.assertEqual(parameters["coordinate_bound"], 123.5)
            self.assertEqual(parameters["max_rounding_error"], 1e-9)
            self.assertEqual([u["vertex"] for u in parameters["updates"]],
                             [18446744073709551614, 9007199254740993, 3])
            self.assertTrue(all(u["position"][2] == authored for u in parameters["updates"]))
            self.assertEqual(goal, {"command": "check_goals", "goals": [{"kind": "fixture"}]})

    def test_subset_requires_exact_selected_count_including_unchanged(self):
        with Client(self.binary) as client:
            doc = PolygonDocument(client)
            fn = lambda x, y, z: (x, y, z) if x == 1 else None
            for count in (None, 0, 2):
                with self.subTest(count=count), self.assertRaises(ValueError):
                    doc.map_vertices(fn, count=count)
            self.assertIsNone(doc.map_vertices(fn, count=1))
            result = doc.map_vertices(lambda x, y, z: (x, y, .5) if x == 1 else None, count=1)
            updates = result["request"]["commands"][0]["operation"]["parameters"]["updates"]
            self.assertEqual(updates, [{"vertex": 9007199254740993, "position": [1, 1.25, .5]}])
            self.assertEqual(result["request"]["expected_revision"], 7)

    def test_bad_callbacks_counts_and_coordinates_never_publish(self):
        with Client(self.binary) as client:
            doc = PolygonDocument(client)
            for count in (True, -1, 1.0, 100001):
                with self.subTest(count=count), self.assertRaises(ValueError):
                    doc.map_vertices(lambda *p: p, count=count)
            with self.assertRaises(TypeError):
                doc.map_vertices(None)
            for option in ("coordinate_bound", "max_rounding_error"):
                for invalid in (True, -1, float("inf"), float("nan"), "1"):
                    with self.subTest(option=option, invalid=invalid), self.assertRaises(ValueError):
                        doc.map_vertices(lambda *p: p, **{option: invalid})
            for position in ([0, 0], [0, 0, 0, 0], [True, 0, 0],
                             [float("nan"), 0, 0], [0, float("inf"), 0], ["0", 0, 0]):
                with self.subTest(position=position), self.assertRaises(ValueError):
                    doc.map_vertices(lambda *p: position)
            def fail(*position):
                raise LookupError("callback failed")
            with self.assertRaisesRegex(LookupError, "callback failed"):
                doc.map_vertices(fail)
            self.assertIsNone(client.pending_request)
            self.assertEqual(client.inspect()["revision"], 7)

    def test_noop_and_goal_only_transaction(self):
        with Client(self.binary) as client:
            doc = PolygonDocument(client)
            self.assertIsNone(doc.map_vertices(lambda *p: None, count=0))
            self.assertIsNone(doc.map_vertices(lambda *p: p))
            self.assertEqual(client.inspect()["request_count"], 3)
            result = doc.map_vertices(lambda *p: None, count=0, goals=[{"kind": "fixture"}])
            self.assertEqual(result["request"]["commands"],
                             [{"command": "check_goals", "goals": [{"kind": "fixture"}]}])

    def test_sub_ulp_authored_change_is_sent_without_rounding(self):
        with Client(self.binary) as client:
            result = PolygonDocument(client).map_vertices(
                lambda x, y, z: (x, y + 1e-12, z), max_rounding_error=0)
            updates = result["request"]["commands"][0]["operation"]["parameters"]["updates"]
            self.assertEqual(len(updates), 3)
            self.assertEqual(updates[0]["position"][1], .25 + 1e-12)

    def test_intervening_requests_invalidate_even_same_revision_source_replacement(self):
        for command in ("inspect", "mutate", "replace_source"):
            for noop in (False, True):
                with self.subTest(command=command, noop=noop), Client(self.binary) as client:
                    ran = []
                    def fn(*position):
                        if not ran:
                            ran.append(True)
                            thread = threading.Thread(target=lambda: client.call({"command": command}))
                            thread.start()
                            thread.join(timeout=5)
                            self.assertFalse(thread.is_alive())
                        return None if noop else position
                    with self.assertRaisesRegex(RuntimeError, "snapshot is stale"):
                        PolygonDocument(client).map_vertices(fn, count=0 if noop else None)
                    self.assertEqual(client.inspect()["request_count"], 3)
                    self.assertIsNone(client.pending_request)

    def test_oversized_map_is_not_chunked_or_published(self):
        with Client(self.binary) as client:
            client.call({"command": "fixture", "vertices": 20000})
            with self.assertRaisesRegex(ValueError, "1 MiB"):
                PolygonDocument(client).map_vertices(lambda *p:
                    (0.12345678901234567, 0.23456789012345678, 0.34567890123456789))
            self.assertIsNone(client.pending_request)
            state = client.inspect()
            self.assertEqual(state["request_count"], 3)
            self.assertEqual(state["revision"], 7)

    def test_native_map_and_rejections_are_atomic(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required; no Rust builds performed")
        with Client(binary, reference=True) as client:
            try:
                client.describe_operation("set_vertex_positions")
            except KernelError:
                self.skipTest("existing CLI does not expose set_vertex_positions")
            doc = PolygonDocument(client)
            doc.build(IndexedMesh([(0, 0, 0), (1, 0, 0), (2, 0, 0),
                                   (0, 1, 0), (1, 1, 0), (2, 1, 0)],
                                  [(0, 1, 4, 3), (1, 2, 5, 4)]))
            before = doc.inspect()
            for fn, options in (
                    (lambda x, y, z: (x, y, 1 if x == 2 and y == 1 else 0), {}),
                    (lambda x, y, z: (x + 2e6, y, z), {}),
                    (lambda x, y, z: (x + 0.12345678901234567, y, z),
                     {"max_rounding_error": 1e-12})):
                with self.assertRaises(KernelError):
                    doc.map_vertices(fn, **options)
                rejected = doc.inspect()
                self.assertEqual(rejected["revision"], before["revision"])
                self.assertEqual(rejected["mesh"], before["mesh"])
            result = doc.map_vertices(lambda x, y, z: (x*x + .25, y, z))
            self.assertEqual(result["receipt"]["backend"], "explicit-reference")
            after = doc.inspect()
            self.assertEqual(after["document_id"], before["document_id"])
            self.assertEqual(after["revision"], before["revision"] + 1)
            self.assertEqual(after["mesh"]["edge_details"], before["mesh"]["edge_details"])
            for identity, (x, y, z) in before["mesh"]["vertex_details"].items():
                self.assertEqual(after["mesh"]["vertex_details"][identity], [x*x + .25, y, z])


if __name__ == "__main__":
    unittest.main()
