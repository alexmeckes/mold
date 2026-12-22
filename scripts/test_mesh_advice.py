"""Nonpublishing advice against an existing mesh-cli using explicit CPU reference."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))

from mold._legacy.mesh_advice import assess_surfaces, explain_failure, probe_bevel, review_changes
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_program import Parameter, Program, ProgramDocument

BINARY = Path(os.environ.get("MESH_TEST_BINARY", ROOT / "target/release/mesh-cli")).resolve()


def face(direction):
    query = dict(kind="normal", direction=direction, min_dot=.999)
    return dict(source=dict(kind="query", query=query), entity_kind="face", min_count=1, max_count=1)


TOP = face([0, 0, 1])
SIDE = face([1, 0, 0])
RIMS = [dict(source=dict(kind="edges", target=f), entity_kind="edge",
             min_count=4, max_count=4) for f in (TOP, SIDE)]
EDGE = dict(source=dict(kind="intersection", targets=RIMS), entity_kind="edge", min_count=1, max_count=1)
INSET = dict(kind="inset", distance=.6)


class TrialTests(unittest.TestCase):
    def setUp(self):
        self.client = Client(BINARY, reference=True)
        self.addCleanup(self.client.close)
        self.client.apply([dict(command="operation", operation=dict(
            kind="primitive", parameters=dict(kind="box", size=[2, 2, 1])), output_prefix="body")])
        self.source = self.client.inspect()
        self.guard = dict(expected_document_id=self.source["document_id"], expected_revision=1)

    def test_same_inset_different_faces_and_count_mismatch(self):
        targets = dict(top=TOP, side=SIDE, wrong=dict(TOP, min_count=2, max_count=2))
        report = assess_surfaces(self.client, targets, INSET, **self.guard)
        self.assertEqual(report["accepted_surfaces"], ["top"])
        top, side, wrong = report["trials"]
        self.assertEqual(top["difference"]["candidate_counts"]["faces"], 10)
        self.assertIn("smaller inset", side["failure"]["suggestion"])
        self.assertEqual(wrong["failure"]["diagnostic"]["candidate_count"], 1)
        self.assertIn("Resolve", wrong["failure"]["suggestion"])
        self.assertEqual(self.client.inspect(), self.source)

    def test_unsorted_trials_and_no_accepted_width(self):
        with patch.object(self.client, "call", wraps=self.client.call) as calls:
            result = probe_bevel(self.client, EDGE, [.5, .375, .125, .75], **self.guard)
        self.assertEqual(result["largest_accepted_width"], .375)
        self.assertEqual([t["accepted"] for t in result["trials"]], [False, True, True, False])
        self.assertIn("smaller", result["trials"][0]["failure"]["suggestion"])
        tokens = [c.args[0]["token"] for c in calls.call_args_list if c.args[0]["command"] == "discard"]
        self.assertEqual(len(tokens), 2)
        for token in tokens:
            with self.assertRaises(KernelError):
                self.client.inspect_preview(token)
        rejected = probe_bevel(self.client, EDGE, [.5, .7], **self.guard)
        self.assertIsNone(rejected["largest_accepted_width"])
        self.assertEqual(self.client.inspect(), self.source)

    def test_refine_bracket_with_native_trials(self):
        report = probe_bevel(self.client, EDGE, [.5, .25], refine_steps=5, **self.guard)
        self.assertEqual(len(report["trials"]), 7)
        self.assertEqual(report["largest_accepted_width"], .4921875)
        self.assertEqual(report["next_rejected_width"], .5)
        for widths in ([.125, .25], [.5, .75]):
            report = probe_bevel(self.client, EDGE, widths, refine_steps=5, **self.guard)
            self.assertEqual(len(report["trials"]), 2)
            self.assertIsNone(report["next_rejected_width"])
        with self.assertRaises(ValueError):
            probe_bevel(self.client, EDGE, [.5, .25], refine_steps=31, **self.guard)
        self.assertEqual(self.client.inspect(), self.source)

    def test_tiny_trial_and_nested_diagnostic(self):
        result = probe_bevel(self.client, EDGE, [1e-14, .125], **self.guard)
        self.assertEqual(result["largest_accepted_width"], .125)
        failure = result["trials"][0]["failure"]
        self.assertNotIn("smaller", failure["suggestion"])
        wrapped = dict(ok=False, diagnostic=dict(code="program_failed", step="corner",
                                                 cause=failure["diagnostic"]))
        advice = explain_failure(wrapped)
        self.assertEqual(advice["code"], failure["code"])
        self.assertEqual(advice["diagnostic"]["step"], "corner")
        self.assertEqual(self.client.inspect(), self.source)

    def test_native_goal_rejection(self):
        goal = dict(kind="topology", vertices=8, edges=12, faces=6, components=1, closed_components=1)
        result = probe_bevel(self.client, EDGE, [.1], goals=[goal], **self.guard)
        self.assertEqual(result["trials"][0]["failure"]["code"], "goal_failed")
        self.assertIsNone(result["largest_accepted_width"])
        self.assertEqual(self.client.inspect(), self.source)

    def test_stale_guards_and_bad_inputs(self):
        for guard in (dict(self.guard, expected_revision=0), dict(self.guard, expected_document_id="old"),
                      dict(self.guard, expected_revision=True)):
            with self.assertRaises(ValueError):
                probe_bevel(self.client, EDGE, [.25], **guard)
        for widths in ([], [0], [float("nan")], [float("inf")], [-1], [True], [.1] * 33):
            with self.assertRaises(ValueError):
                probe_bevel(self.client, EDGE, widths, **self.guard)
        with self.assertRaises(ValueError):
            probe_bevel(self.client, RIMS[0], [.1], **self.guard)
        with self.assertRaises(KernelError) as error:
            self.client.call(dict(command="prepare", request_id="old", commands=[], expected_revision=0))
        self.assertEqual(explain_failure(error.exception)["code"], "stale_revision")
        self.assertEqual(self.client.inspect(), self.source)

    def test_intervening_request_invalidates_batch(self):
        send = self.client._call

        def interleave(request, on_send=None):
            if request["command"] == "prepare":
                send({"command": "inspect", "detail": "compact"})
            return send(request, on_send=on_send)

        with patch.object(self.client, "_call", side_effect=interleave):
            with self.assertRaisesRegex(RuntimeError, "intervening"):
                probe_bevel(self.client, EDGE, [.1], **self.guard)
        self.assertEqual(self.client.inspect(), self.source)


class ChangeTests(unittest.TestCase):
    def test_unexpected_missing_complete_and_truncated(self):
        (ROOT / "artifacts/local").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts/local") as directory:
            before, after = Path(directory) / "before.json", Path(directory) / "after.json"
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(Program().add("body", "box", size=[2, 2, Parameter("height", 1, .25, 3)]))
                doc.save(before)
                doc.set_parameters(height=1.5)
                doc.save(after)
                identity = client.identity()
                with self.assertRaisesRegex(ValueError, "active program"):
                    assess_surfaces(client, {"top": TOP}, INSET, expected_document_id=identity["document_id"],
                                    expected_revision=identity["revision"])
            options = dict(binary=BINARY, reference=True)
            expected = [["program", "parameters", "height", "value"], ["mesh", "bounds", "max", 2],
                        ["mesh", "bounds", "min", 2], ["mesh", "signed_volume"], ["mesh", "surface_area"]]
            complete = review_changes(before, after, expected=expected, **options)
            self.assertTrue(complete["paths_match"])
            wrong = review_changes(before, after, expected=[["mesh", "vertices"]], **options)
            self.assertFalse(wrong["paths_match"])
            self.assertEqual(wrong["missing"], [["mesh", "vertices"]])
            self.assertEqual(wrong["unexpected"], expected)
            partial = review_changes(before, after, expected=[], max_changes=0, **options)
            self.assertFalse(partial["paths_match"])
            self.assertEqual(partial["incomplete_domains"], ["program", "mesh"])


if __name__ == "__main__":
    unittest.main()
