"""Read-only quality policy contract tests; no engine or compiler required."""
from copy import deepcopy
from pathlib import Path
import math
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"sdk/python"))
from mold._legacy.mesh_quality import assess_mesh_quality


OPTIONS = {"max_samples_per_direction": 256, "max_triangle_tests": 2000000,
           "hotspot_limit": 16}


def distribution(value, count=2):
    return dict.fromkeys(("min", "max", "mean", "rms", "p05", "median", "p95"), value) | {"count": count}


def envelope():
    return {"document_id": 99, "revision": 2**63+3, "executor": "cpu_diagnostic",
            "read_only": True, "published": False,
            "report": {"options": deepcopy(OPTIONS), "represented_triangles": 2,
                       "triangle_shape": distribution(.5),
                       "triangle_minimum_angle_degrees": distribution(30),
                       "triangle_edge_ratio": distribution(2),
                       "reference": {"scope": "sampled_not_certified",
                                     "maximum_sampled_distance": .1,
                                     "maximum_sampled_normal_deviation_degrees": 15,
                                     **{direction: {"samples": 2,
                                                    "distance": distribution(.1),
                                                    "normal_deviation_degrees": distribution(15)}
                                        for direction in ("candidate_to_reference", "reference_to_candidate")}}}}


class Client:
    def __init__(self):
        self.response = envelope()
        self.requests = []

    def call(self, request):
        self.requests.append(request)
        return self.response


class QualityPolicyTests(unittest.TestCase):
    def assess(self, client=None, policy=None, **kwargs):
        return assess_mesh_quality(client or Client(), policy or {"minimum_triangle_shape": .5},
                                   expected_revision=2**63+3, **kwargs)

    def test_inclusive_limits_and_independent_failure(self):
        policy = {"minimum_triangle_shape": .5, "minimum_triangle_angle_degrees": 30,
                  "maximum_triangle_edge_ratio": 2, "maximum_sampled_distance": .1,
                  "maximum_sampled_normal_deviation_degrees": 15}
        report = self.assess(policy=policy, reference={})
        self.assertEqual(report["status"], "pass")
        policy["minimum_triangle_shape"] = .6
        report = self.assess(policy=policy, reference={})
        self.assertEqual(report["status"], "fail")
        self.assertEqual(report["checks"]["minimum_triangle_shape"]["status"], "fail")
        self.assertEqual(report["checks"]["maximum_triangle_edge_ratio"]["status"], "pass")

    def test_revision_reference_and_report_are_snapshots(self):
        client = Client()
        reference = {"vertices": {str(2**64-1): [1, 2, 3]}}
        options = {"hotspot_limit": 8}
        client.response["report"]["options"]["hotspot_limit"] = 8
        policy = {"minimum_triangle_shape": .5}
        report = self.assess(client, policy, reference=reference, options=options)
        self.assertEqual(client.requests[0]["expected_revision"], 2**63+3)
        self.assertEqual(client.requests[0]["command"], "inspect_mesh_quality")
        self.assertEqual(reference, report["reference"])
        reference["vertices"][str(2**64-1)][0] = 9
        options["hotspot_limit"] = 1
        policy["minimum_triangle_shape"] = 1
        client.response["report"]["triangle_shape"]["min"] = 0
        self.assertEqual(report["reference"]["vertices"][str(2**64-1)][0], 1)
        self.assertEqual(report["options"]["hotspot_limit"], 8)
        self.assertEqual(report["policy"]["minimum_triangle_shape"], .5)
        self.assertEqual(report["inspection"]["report"]["triangle_shape"]["min"], .5)

    def test_invalid_policy_options_revision_never_send(self):
        client = Client()
        for policy in ({}, {"unknown": 1}, {"minimum_triangle_shape": True},
                       {"minimum_triangle_shape": 1.1}, {"minimum_triangle_angle_degrees": 61},
                       {"maximum_triangle_edge_ratio": .9}, {"maximum_sampled_distance": -.1},
                       {"maximum_sampled_normal_deviation_degrees": 181}):
            with self.subTest(policy=policy), self.assertRaises(ValueError):
                assess_mesh_quality(client, policy, expected_revision=1)
        for value in (math.inf, math.nan, 10**400, True, "0.5"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.assess(client, {"minimum_triangle_shape": value})
        for options in ({"bad": 1}, {"hotspot_limit": 0}, {"hotspot_limit": True},
                        {"max_samples_per_direction": 4097}, {"max_triangle_tests": 2000001}):
            with self.subTest(options=options), self.assertRaises(ValueError):
                self.assess(client, options=options)
        for revision in (True, -1, 2**64, 1.0):
            with self.assertRaises(ValueError):
                assess_mesh_quality(client, {"minimum_triangle_shape": .5}, expected_revision=revision)
        self.assertEqual(client.requests, [])

    def test_sampled_limit_needs_reference_and_strict_input_json(self):
        client = Client()
        for reference in (None, [], {"value": math.nan}, {"value": "x"*1048576}):
            with self.subTest(reference=repr(reference)[:30]), self.assertRaises(ValueError):
                self.assess(client, {"maximum_sampled_distance": 1}, reference=reference)
        self.assertEqual(client.requests, [])

    def test_empty_requested_triangle_domain_fails(self):
        client = Client()
        client.response["report"]["represented_triangles"] = 0
        client.response["report"]["triangle_shape"] = None
        result = self.assess(client, {"minimum_triangle_shape": 0})
        self.assertEqual(result["status"], "fail")
        self.assertEqual(result["checks"]["minimum_triangle_shape"]["reason"], "empty_triangle_domain")

    def test_native_moment_roundoff_does_not_change_extreme_policy(self):
        client = Client()
        client.response["report"]["triangle_shape"].update(mean=.5000000000000001, rms=.5000000000000001)
        self.assertEqual(self.assess(client)["status"], "pass")

    def test_minimum_angle_plausibility_allows_only_tiny_roundoff(self):
        client = Client()
        policy = {"minimum_triangle_angle_degrees": 60}
        client.response["report"]["triangle_minimum_angle_degrees"] = distribution(120)
        with self.assertRaisesRegex(ValueError, "Out-of-range"):
            self.assess(client, policy)
        observed = 60 + math.ulp(60)
        client.response["report"]["triangle_minimum_angle_degrees"] = distribution(observed)
        report = self.assess(client, policy)
        self.assertEqual(report["status"], "pass")
        self.assertEqual(report["checks"]["minimum_triangle_angle_degrees"]["observed"], observed)
        client.response["report"]["triangle_minimum_angle_degrees"] = distribution(60 - math.ulp(60))
        self.assertEqual(self.assess(client, policy)["status"], "fail")

    def test_cyclic_deep_and_non_json_reference_reject_before_send(self):
        cyclic = {}; cyclic["cycle"] = cyclic
        deep = {}
        for _ in range(66):
            deep = {"child": deep}
        client = Client()
        for reference in (cyclic, deep, {1: "key"}, {"tuple": (1, 2)}, {"value": object()}):
            with self.assertRaises(ValueError):
                self.assess(client, reference=reference)
        self.assertEqual(client.requests, [])

    def test_malformed_diagnostics_fail_closed(self):
        changes = [lambda r: r.pop("report"), lambda r: r.update(revision=1),
                   lambda r: r.update(read_only=False), lambda r: r.update(published=True),
                   lambda r: r.update(executor="gpu"),
                   lambda r: r["report"].update(options={}),
                   lambda r: r["report"].update(represented_triangles=True),
                   lambda r: r["report"].pop("triangle_shape"),
                   lambda r: r["report"]["triangle_shape"].update(min=math.nan),
                   lambda r: r["report"]["triangle_shape"].update(min=True),
                   lambda r: r["report"]["triangle_shape"].update(count=0),
                   lambda r: r["report"]["triangle_shape"].update(max=.1)]
        for change in changes:
            client = Client(); change(client.response)
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.assess(client)

    def test_sampled_missing_direction_and_inconsistent_combined_fail(self):
        for field, value in (("scope", "certified"), ("maximum_sampled_distance", math.nan),
                             ("maximum_sampled_distance", .01), ("reference_to_candidate", {})):
            client = Client(); client.response["report"]["reference"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.assess(client, {"maximum_sampled_distance": 1}, reference={})
        client = Client()
        client.response["report"]["reference"]["reference_to_candidate"]["samples"] = 0
        with self.assertRaises(ValueError):
            self.assess(client, {"maximum_sampled_distance": 1}, reference={})

    def test_kernel_error_propagates_without_retry(self):
        client = Client()
        def reject(request):
            client.requests.append(request)
            raise RuntimeError("stale revision")
        client.call = reject
        with self.assertRaisesRegex(RuntimeError, "stale revision"):
            self.assess(client)
        self.assertEqual(len(client.requests), 1)


if __name__ == "__main__":
    unittest.main()
