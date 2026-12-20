"""Fail-closed attribute audit SDK tests, no compiler or engine required."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"sdk/python"))
from mold._legacy.mesh_attribute_preservation import assess_attribute_preservation, require_attribute_preservation, _SCOPE

REVISION = 2**63+3
MESH = {"vertices": {str(i): [0, 0, 0] for i in (1, 2, 2**64-1)},
        "faces": {"2": {"material": 0}}, "edges": {str(i): {} for i in range(3)}}


def envelope():
    return {"document_id": "document-test", "revision": REVISION, "candidate_scope": "current_document",
            "executor": "cpu_diagnostic", "read_only": True, "published": False,
            "report": {"passed": True, "scope": _SCOPE, "options": {"hotspot_limit": 16},
                       "protected_vertices": 3, "protected_edges": 3, "failed_vertices": 0,
                       "failed_edges": 0, "total_failures": 0, "channel_availability_exact": True,
                       "material_shading_labels_exact": True, "global_failures": [],
                       "missing_channel_availability": None, "extra_channel_availability": None,
                       "missing_material_shading_label": None, "extra_material_shading_label": None,
                       "vertex_hotspots": [], "edge_hotspots": []}}


class Client:
    def __init__(self):
        self.response = envelope()
        self.requests = []

    def call(self, request):
        self.requests.append(request)
        return self.response


class AttributeTests(unittest.TestCase):
    def assess(self, client=None, **kwargs):
        return assess_attribute_preservation(client or Client(), MESH, expected_revision=REVISION, **kwargs)

    def test_explicit_guard_and_full_failure_evidence(self):
        c = Client()
        self.assertTrue(require_attribute_preservation(c, MESH, expected_revision=REVISION)["passed"])
        r = c.response["report"]
        r.update(passed=False, total_failures=1, channel_availability_exact=False,
                 global_failures=["channel_availability_changed"],
                 missing_channel_availability={"uv1": True, "color": False})
        self.assertEqual(self.assess(c)["status"], "fail")
        with self.assertRaises(ValueError) as context:
            require_attribute_preservation(c, MESH, expected_revision=REVISION)
        self.assertEqual(context.exception.assessment["inspection"]["report"], r)
        self.assertEqual(str(context.exception), "Attribute preservation audit failed")
        self.assertTrue(all(q["command"] == "inspect_attribute_preservation" for q in c.requests))

    def test_inputs_and_evidence_are_independent_snapshots(self):
        c = Client()
        reference, candidate, options = deepcopy(MESH), deepcopy(MESH), {"hotspot_limit": 8}
        c.response["candidate_scope"] = "provided"
        c.response["report"]["options"] = deepcopy(options)
        assessment = assess_attribute_preservation(c, reference, expected_revision=REVISION,
                                                  candidate=candidate, options=options)
        reference["vertices"].clear()
        candidate["faces"].clear()
        options["hotspot_limit"] = 1
        c.response["report"]["passed"] = False
        c.requests[0]["reference"]["faces"].clear()
        self.assertTrue(assessment["reference"]["vertices"])
        self.assertTrue(assessment["reference"]["faces"])
        self.assertTrue(assessment["candidate"]["faces"])
        self.assertEqual(assessment["options"], {"hotspot_limit": 8})
        self.assertTrue(assessment["passed"])
        self.assertTrue(assessment["inspection"]["report"]["passed"])

    def test_invalid_inputs_never_send(self):
        c = Client()
        for revision in (True, -1, 2**64, 1.0):
            with self.assertRaises(ValueError):
                assess_attribute_preservation(c, MESH, expected_revision=revision)
        for options in ({"bad": 1}, {"hotspot_limit": True}, {"hotspot_limit": 0}, {"hotspot_limit": 65}):
            with self.assertRaises(ValueError): self.assess(c, options=options)
        for reference in ({}, None, [], {"vertices": {}, "faces": {}}, {"vertices": [float("nan")]}):
            with self.assertRaises(ValueError):
                assess_attribute_preservation(c, reference, expected_revision=REVISION)
        cyclic = {}; cyclic["vertices"] = cyclic
        with self.assertRaises(ValueError):
            assess_attribute_preservation(c, cyclic, expected_revision=REVISION)
        self.assertEqual(c.requests, [])

    def test_malformed_or_contradictory_reports_fail_closed(self):
        mutations = [lambda e: e.update(revision=0), lambda e: e.update(revision=True),
                     lambda e: e.update(candidate_scope="provided"), lambda e: e.update(read_only=False),
                     lambda e: e.update(published=True), lambda e: e.update(report={}),
                     lambda e: e["report"].update(passed=False),
                     lambda e: e["report"].update(scope="appearance certified"),
                     lambda e: e["report"].update(total_failures=True),
                     lambda e: e["report"].update(failed_vertices=1, total_failures=1, passed=False),
                     lambda e: e["report"].update(channel_availability_exact=False),
                     lambda e: e["report"].update(extra_material_shading_label={"material": 0, "smooth_shading": False}),
                     lambda e: e["report"].update(global_failures=["unknown"]),
                     lambda e: e["report"].update(vertex_hotspots=[{}])]
        for mutation in mutations:
            c = Client(); mutation(c.response)
            with self.subTest(response=c.response), self.assertRaises(ValueError): self.assess(c)

    def test_prepared_token_routing_and_echo(self):
        c = Client()
        c.response.update(candidate_scope="prepared", token="preview-7")
        assessment = self.assess(c, token="preview-7")
        self.assertEqual(assessment["token"], "preview-7")
        self.assertEqual(c.requests[0]["token"], "preview-7")
        self.assertNotIn("candidate", c.requests[0])
        self.assertTrue(require_attribute_preservation(c, MESH, expected_revision=REVISION,
                                                       token="preview-7")["passed"])
        for echo in (None, "preview-8", True):
            c.response["token"] = echo
            with self.assertRaises(ValueError): self.assess(c, token="preview-7")
        for token in ("", True, 7, []):
            invalid = Client()
            with self.assertRaises(ValueError): self.assess(invalid, token=token)
            self.assertEqual(invalid.requests, [])
        invalid = Client()
        with self.assertRaises(ValueError): self.assess(invalid, token="preview-7", candidate=MESH)
        self.assertEqual(invalid.requests, [])

    def test_vertex_failure_witness_checks(self):
        c = Client(); r = c.response["report"]
        r.update(passed=False, total_failures=1, failed_vertices=1,
                 vertex_hotspots=[{"source_vertex": 2**64-1, "reasons": ["position_changed"],
                                   "source_position_bits": [0,0,0], "candidate_position_bits": [1,0,0],
                                   "source_class_count": 1, "candidate_class_count": 1,
                                   "missing_class": None, "extra_class": None}])
        self.assertFalse(self.assess(c)["passed"])
        r["vertex_hotspots"][0]["reasons"] = []
        with self.assertRaises(ValueError): self.assess(c)


if __name__ == "__main__": unittest.main()
