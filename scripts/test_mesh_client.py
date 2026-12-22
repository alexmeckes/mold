#!/usr/bin/env python3
"""Focused SDK transport tests; no GPU or live kernel required."""
import pathlib
import sys
import tempfile
import textwrap
import unittest
from unittest.mock import patch
from types import MappingProxyType

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError, RequestTimeout
from mold._legacy.mesh_program import ProgramDocument

FAKE = '''#!/usr/bin/env python3
import json, sys, time
revision=0
geometry='ordinary'
request_count=0
for line in sys.stdin:
    request_count+=1
    request=json.loads(line)
    command=request['command']
    if command=='slow': time.sleep(.2)
    if command=='load' and request['path']=='slow.native': time.sleep(.2)
    if command in ('precise_begin','precise_load','asset_begin','asset_load') and request.get('slow'): time.sleep(.2)
    if command in ('commit','discard') and request.get('token')=='slow-token': time.sleep(.2)
    if command=='bad' or request.get('reject'):
        print(json.dumps({'ok':False,'error':'expected rejection','diagnostic':{'code':'fixture'},'revision':revision}),flush=True)
        continue
    if command=='program_failure':
        diagnostic={'code':'program_failed','step':'body','condition':'step_execution_failed',
                    'cause':{'code':'unsupported_operation','condition':'plane_capped_profile represented triangulation changes authored orientation'}}
        print(json.dumps({'ok':False,'error':'construction program body: step_execution_failed',
                          'diagnostic':diagnostic,'revision':revision}),flush=True)
        continue
    result={'revision':revision,'request':request,'request_count':request_count}
    if command=='load':
        if request['expected_revision'] != revision:
            print(json.dumps({'ok':False,'error':'stale revision','revision':revision}),flush=True)
            continue
        revision=18446744073709551614
        result['revision']=revision
    if command in ('precise_begin','precise_load'): geometry='precise'
    if command in ('asset_begin','asset_load'): geometry='asset_scope'
    if command=='describe_operation':
        result={'geometry':geometry,'operation':request['operation'],'request_count':request_count,'request':request}
    if command=='inspect': result['id']=18446744073709551614
    if command=='large':
        sys.stderr.write('e'*200000); sys.stderr.flush()
        result['data']='x'*200000
    if command=='apply':
        revision=17
        result={'receipt':{'revision':2},'current_revision':revision,'request':request}
    if command=='prepare': result={'token':'opaque-token','base_revision':revision,'request':request}
    if command=='commit':
        revision+=1
        result={'current_revision':revision,'receipt':{'revision':revision},'request':request}
    print(json.dumps({'ok':True,'result':result}),flush=True)
'''


class ClientTests(unittest.TestCase):
    def test_program_parameter_values_legacy_adapter_and_collision_names(self):
        class LegacyAdapter:
            def __init__(self):
                self.calls = []
            def apply(self, commands):
                self.calls.append(commands)
                return {"receipt": "unchanged"}
        client = LegacyAdapter()
        doc = ProgramDocument(client)
        values = {"detail": 0.12, "values": 2.35, "request_id": -0.27}
        self.assertEqual(doc.set_parameters(**values), {"receipt": "unchanged"})
        self.assertEqual(doc.set_parameter_values(MappingProxyType(values)),
                         {"receipt": "unchanged"})
        self.assertEqual(client.calls, [[{"command": "set_parameters", "values": values}]] * 2)

    def test_program_parameter_values_legacy_full_wire_is_unchanged(self):
        with Client(self.binary) as client, patch("mold._legacy.mesh_kernel.uuid.uuid4", return_value="fixed"):
            client.revision = 7
            result = ProgramDocument(client).set_parameters(detail=0.12, values=2.35, request_id=-0.27)
            self.assertEqual(result["request"], {
                "command": "apply", "expected_revision": 7, "request_id": "fixed",
                "commands": [{"command": "set_parameters",
                              "values": {"detail": 0.12, "values": 2.35, "request_id": -0.27}}]})
            self.assertEqual(result["receipt"], {"revision": 2})
            self.assertEqual(client.revision, 17)
            self.assertEqual(client.inspect()["request_count"], 2)

    def test_program_parameter_values_compact_and_full_mapping_receipts(self):
        for detail in ("compact", "full"):
            with self.subTest(detail=detail), Client(self.binary) as client:
                client.revision = 7
                values = MappingProxyType({"length": 2.35, "detail": 0.12,
                                           "values": 4.0, "request_id": -0.27})
                result = ProgramDocument(client).set_parameter_values(values, detail=detail)
                self.assertEqual(result["request"]["detail"], detail)
                self.assertEqual(result["request"]["commands"],
                                 [{"command": "set_parameters", "values": dict(values)}])
                self.assertEqual(result["request"]["expected_revision"], 7)
                self.assertEqual(result["receipt"], {"revision": 2})
                self.assertEqual(client.revision, 17)
                self.assertEqual(client.inspect()["request_count"], 2)

    def test_program_parameter_values_invalid_detail_and_mapping_send_nothing(self):
        with Client(self.binary) as client:
            doc = ProgramDocument(client)
            with self.assertRaises(ValueError):
                doc.set_parameter_values({"detail": 1.0}, detail="summary")
            with self.assertRaises(TypeError):
                doc.set_parameter_values([("length", 2.35)])
            self.assertIsNone(client.revision)
            self.assertIsNone(client.pending_request)
            self.assertEqual(client.inspect()["request_count"], 1)

    def test_program_inspection_uses_pinned_source_and_optional_detail(self):
        with Client(self.binary) as client:
            doc = ProgramDocument(client)
            for detail in (None, "compact", "full"):
                request = doc.inspect_program(document_id="source", revision=42, detail=detail)["request"]
                self.assertEqual(request["expected_revision"], 42)
                self.assertEqual(request["expected_document_id"], "source")
                self.assertEqual(request.get("detail"), detail)
            with self.assertRaises(ValueError):
                doc.inspect_program(document_id="source", revision=42, detail="truncated")

    def test_retained_path_uses_explicit_document_and_revision(self):
        with Client(self.binary) as client:
            revision = (1 << 64) - 2
            result = ProgramDocument(client).inspect_path(
                "bend", document_id="observed", revision=revision, distances=(0.125,))
            self.assertEqual(result["request"], {
                "command": "inspect_document_path", "name": "bend",
                "expected_document_id": "observed", "expected_revision": revision,
                "distances": [0.125]})

    def test_retained_path_ideal_parameterization_is_explicit_and_validated(self):
        with Client(self.binary) as client:
            doc = ProgramDocument(client)
            request = doc.inspect_path(
                "source", document_id="observed", revision=7, distances=[2., 0., 2.],
                parameterization="ideal_clothoid_arclength")["request"]
            self.assertEqual(request, {"command": "inspect_document_path",
                "expected_document_id": "observed", "expected_revision": 7,
                "name": "source", "distances": [2., 0., 2.],
                "parameterization": "ideal_clothoid_arclength"})
            arc = doc.inspect_path(
                "bend", document_id="observed", revision=7, distances=[1.25, 0., 1.25],
                parameterization="ideal_arc_arclength")["request"]
            self.assertEqual(arc["parameterization"], "ideal_arc_arclength")
            self.assertEqual(arc["distances"], [1.25, 0., 1.25])
            with self.assertRaises(ValueError):
                doc.inspect_path("source", document_id="observed", revision=7,
                                 parameterization="sampled")
            self.assertEqual(client.inspect()["request_count"], 3)

    def test_command_discovery_scope_is_opt_in(self):
        with Client(self.binary) as client:
            self.assertNotIn("scope", client.describe_command("select_normal")["request"])
            for scope in ("transaction", "top_level"):
                result = client.describe_command("select_normal", scope=scope)
                self.assertEqual(result["request"]["scope"], scope)
            result = client.describe_command("select_normal", scope="transaction", detail="compact")
            self.assertEqual(result["request"], {"command":"describe_command","command_name":"select_normal",
                                               "scope":"transaction","detail":"compact"})
            with self.assertRaises(ValueError):
                client.describe_command("select_normal", detail="invalid")
            with self.assertRaises(ValueError):
                client.describe_command("select_normal", scope="nested")

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.binary = pathlib.Path(self.directory.name) / "fake-kernel"
        self.binary.write_text(textwrap.dedent(FAKE))
        self.binary.chmod(0o755)

    def tearDown(self):
        self.directory.cleanup()

    def test_program_load_compact_uses_known_revision_and_retains_u64(self):
        with Client(self.binary) as client:
            client.inspect()
            result = ProgramDocument(client).load(pathlib.Path('saved.native'), detail='compact')
            self.assertEqual(result['request_count'], 2)
            self.assertEqual(result['request'], {'command': 'load', 'path': 'saved.native',
                                               'detail': 'compact', 'expected_revision': 0})
            self.assertEqual(client.revision, 18446744073709551614)
            result = ProgramDocument(client).load('saved.native', detail='compact')
            self.assertEqual(result['request_count'], 3)
            self.assertEqual(result['request']['expected_revision'], 18446744073709551614)

    def test_program_load_unknown_revision_and_full_defaults_inspect(self):
        for detail in (None, 'full', 'compact'):
            with self.subTest(detail=detail), Client(self.binary) as client:
                if detail != 'compact':
                    client.revision = 99  # Default/full must still refresh before load.
                result = ProgramDocument(client).load('saved.native', detail=detail)
                self.assertEqual(result['request_count'], 2)
                self.assertEqual(result['request']['expected_revision'], 0)
                if detail is None:
                    self.assertNotIn('detail', result['request'])
                else:
                    self.assertEqual(result['request']['detail'], detail)

    def test_program_load_compact_rejects_stale_guard_without_retry(self):
        with Client(self.binary) as client:
            client.revision = 99
            with self.assertRaises(KernelError) as caught:
                ProgramDocument(client).load('saved.native', detail='compact')
            self.assertEqual(str(caught.exception), 'stale revision')
            self.assertEqual(client.revision, 0)
            self.assertEqual(client.inspect()['request_count'], 2)

    def test_program_load_invalid_detail_sends_nothing(self):
        with Client(self.binary) as client:
            with self.assertRaises(ValueError):
                ProgramDocument(client).load('saved.native', detail='summary')
            self.assertIsNone(client.revision)
            self.assertEqual(client.inspect()['request_count'], 1)

    def test_program_load_compact_timeout_retains_exact_request(self):
        with Client(self.binary) as client:
            client.inspect()
            client.timeout = .02
            with self.assertRaises(RequestTimeout):
                ProgramDocument(client).load('slow.native', detail='compact')
            self.assertEqual(client.pending_request, {'command': 'load', 'path': 'slow.native',
                                                     'detail': 'compact', 'expected_revision': 0})
            result = client.recover(timeout=1)
            self.assertEqual(result['request_count'], 2)
            self.assertEqual(client.revision, 18446744073709551614)

    def test_large_responses_stderr_lossless_ids_and_error_continuation(self):
        with Client(self.binary, reference=True) as client:
            self.assertEqual(client.inspect()["id"], 18446744073709551614)
            self.assertEqual(len(client.call({"command": "large"})["data"]), 200000)
            self.assertTrue(client.stderr_tail().endswith("e" * 100))
            with self.assertRaises(KernelError) as error:
                client.call({"command": "bad"})
            self.assertEqual(error.exception.response["diagnostic"]["code"], "fixture")
            self.assertEqual(client.inspect()["revision"], 0)
            self.assertIn("--reference", client._process.args)

    def test_program_failure_renders_typed_cause_through_jsonl(self):
        with Client(self.binary, reference=True) as client:
            with self.assertRaises(KernelError) as caught:
                client.call({"command": "program_failure"})
            error = caught.exception
            self.assertIn("step=body", str(error))
            self.assertIn("unsupported_operation", str(error))
            self.assertIn("plane_capped_profile represented triangulation changes authored orientation", str(error))
            self.assertEqual(error.response["diagnostic"]["cause"]["condition"],
                             "plane_capped_profile represented triangulation changes authored orientation")
            self.assertEqual(client.inspect()["revision"], 0)

    def test_program_failure_summary_is_bounded_and_response_is_lossless(self):
        detail = {"code": "program_failed", "step": "body", "condition": "x" * 10000}
        detail["cause"] = detail  # Defensive against client-created cyclic diagnostics.
        response = {"error": "original", "diagnostic": detail}
        error = KernelError(response)
        self.assertLess(len(str(error)), 1500)
        self.assertIs(error.response, response)
        self.assertEqual(len(error.response["diagnostic"]["condition"]), 10000)
        self.assertIn("further cause detail", str(error))
        self.assertEqual(str(KernelError({"error": "legacy"})), "legacy")

    def test_asset_part_failure_renders_real_guardrail_projection_losslessly(self):
        # Allowlisted projection of curved-guardrail-1xg2xzyf/rejected-setup.json.
        response = {
            "ok": False, "revision": 0,
            "error": 'local part "handrail": construction program Some("surface"): step_execution_failed',
            "diagnostic": {"code": "asset_part_failed", "part": "handrail", "cause": {
                "code": "program_failed", "step": "surface", "condition": "step_execution_failed",
                "cause": {"code": "unsupported_operation",
                          "condition": "sweep f32 affine position exceeds relative extent error bound 2e-6"}}}}
        error = KernelError(response)
        self.assertIs(error.response, response)
        self.assertIn("part=handrail", str(error))
        self.assertIn("step=surface", str(error))
        self.assertIn("code=unsupported_operation", str(error))
        self.assertIn("condition=sweep f32 affine position exceeds relative extent error bound 2e-6", str(error))
        self.assertEqual(response["revision"], 0)

    def test_asset_part_failure_bounds_depth_values_and_ignores_operation_payload(self):
        detail = {"code": "asset_part_failed", "part": "handrail"}
        response = {"error": "wrapper", "diagnostic": detail}
        current = detail
        for _ in range(1000):
            current["cause"] = {"code": "program_failed", "step": "deep", "condition": "x" * 10000}
            current = current["cause"]
        error = KernelError(response)
        self.assertLessEqual(len(str(error)), 1536)
        self.assertIn("further cause detail", str(error))
        self.assertIs(error.response["diagnostic"], detail)
        payload = {"operation": {"GIANT_OPERATION_SENTINEL": [1] * 100000}}
        cycle = {"code": "asset_part_failed", "part": {"not": "scalar"},
                 "step": 1 << 100000, "condition": ["not scalar"], **payload}
        cycle["cause"] = cycle
        response = {"error": {"not": "a display string"}, "diagnostic": cycle}
        error = KernelError(response)
        self.assertLessEqual(len(str(error)), 1536)
        self.assertNotIn("GIANT_OPERATION_SENTINEL", str(error))
        self.assertIn("integer omitted", str(error))
        self.assertIs(error.response["diagnostic"]["operation"], payload["operation"])
        self.assertIs(error.response["diagnostic"]["cause"], cycle)

    def test_asset_part_failure_sanitizes_all_newlines_without_changing_other_errors(self):
        response = {"error": "asset\nmessage\rnext\u2028line",
                    "diagnostic": {"code": "asset_part_failed", "part": "part\r\nname\u0085next",
                                   "cause": {"code": "program_failed", "step": "step\u2029tail",
                                             "condition": "failure\vnext\fline"}}}
        error = KernelError(response)
        self.assertEqual(len(str(error).splitlines()), 1)
        self.assertIn("part=part name next", str(error))
        self.assertIn("step=step tail", str(error))
        self.assertEqual(response["diagnostic"]["cause"]["step"], "step\u2029tail")
        unrelated = {"error": "legacy\nunchanged", "diagnostic": {"code": "other",
                     "cause": {"code": "program_failed", "condition": "hidden"}}}
        self.assertEqual(str(KernelError(unrelated)), "legacy\nunchanged")

    def test_pending_timeout_recovery_never_resends(self):
        with Client(self.binary, timeout=.02) as client:
            request = {"command": "slow", "request_id": "stable-id", "id": 18446744073709551614}
            with self.assertRaises(RequestTimeout) as error:
                client.call(request)
            self.assertEqual(error.exception.request, request)
            self.assertEqual(client.pending_request, request)
            with self.assertRaises(RuntimeError):
                client.inspect()
            self.assertEqual(client.recover(timeout=2)["request"], request)
            self.assertIsNone(client.pending_request)
            self.assertEqual(client.inspect()["revision"], 0)

    def test_discovery_cache_refreshes_after_document_transition(self):
        for command in ("precise_begin", "precise_load", "asset_begin", "asset_load"):
            for delayed in (False, True):
                with self.subTest(command=command, delayed=delayed), Client(self.binary) as client:
                    before = {detail: client.describe_operation("subdivide", detail=detail)
                              for detail in (None, "compact")}
                    for detail in before:
                        self.assertEqual(client.describe_operation("subdivide", detail=detail), before[detail])
                    request = {"command": command, "slow": delayed}
                    if delayed:
                        client.timeout = .02
                        with self.assertRaises(RequestTimeout):
                            client.call(request)
                        client.recover(timeout=2)
                        client.timeout = 60
                    else:
                        client.call(request)
                    for offset, detail in enumerate(before):
                        after = client.describe_operation("subdivide", detail=detail)
                        self.assertEqual(before[detail]["geometry"], "ordinary")
                        self.assertEqual(after["geometry"], "precise" if command.startswith("precise") else "asset_scope")
                        self.assertEqual(after["request_count"], 4 + offset)
                        self.assertEqual(client.describe_operation("subdivide", detail=detail), after)

    def test_rejected_document_transition_preserves_discovery_cache(self):
        for command in ("precise_begin", "precise_load", "asset_begin", "asset_load"):
            with self.subTest(command=command), Client(self.binary) as client:
                before = {detail: client.describe_operation("subdivide", detail=detail)
                          for detail in (None, "compact")}
                with self.assertRaises(KernelError):
                    client.call({"command": command, "reject": True})
                for detail in before:
                    self.assertEqual(client.describe_operation("subdivide", detail=detail), before[detail])

    def test_compact_discovery_cache_is_separate_and_defensively_copied(self):
        with Client(self.binary) as client:
            full = client.describe_operation("subdivide")
            compact = client.describe_operation("subdivide", detail="compact")
            self.assertNotIn("detail", full["request"])
            self.assertEqual(compact["request"]["detail"], "compact")
            self.assertEqual(client.describe_operation("subdivide", detail="full"), full)
            compact["request"]["detail"] = "changed"
            self.assertEqual(client.describe_operation("subdivide", detail="compact")["request"]["detail"], "compact")
            client.call({"command": "precise_begin"})
            self.assertEqual(client.describe_operation("subdivide")["geometry"], "precise")
            self.assertEqual(client.describe_operation("subdivide", detail="compact")["geometry"], "precise")

    def test_compact_prepare_commit_routing_and_explicit_override(self):
        with Client(self.binary) as client:
            preview = client.prepare([], request_id="compact-id", detail="compact")
            self.assertEqual(preview.result["request"]["detail"], "compact")
            self.assertEqual(preview.commit()["request"]["detail"], "compact")
            preview = client.prepare([], detail="compact")
            self.assertEqual(preview.commit(detail="full")["request"]["detail"], "full")
            preview = client.prepare([])
            self.assertNotIn("detail", preview.result["request"])
            self.assertNotIn("detail", preview.commit()["request"])
            preview = client.prepare([])
            with self.assertRaises(ValueError):
                preview.commit(detail="invalid")
            self.assertFalse(preview._consumed)
            preview.discard()
            for action in (lambda: client.prepare([], detail="invalid"),
                           lambda: client.describe_operation("subdivide", detail="invalid")):
                with self.assertRaises(ValueError):
                    action()
            self.assertIsNone(client.pending_request)

    def test_compact_commit_timeout_keeps_exact_pending_request(self):
        with Client(self.binary) as client:
            preview = client.prepare([], detail="compact")
            preview.token = "slow-token"
            client.timeout = .02
            with self.assertRaises(RequestTimeout) as caught:
                preview.commit()
            request = {"command": "commit", "token": "slow-token", "detail": "compact"}
            self.assertEqual(caught.exception.request, request)
            self.assertEqual(client.pending_request, request)
            self.assertTrue(preview._consumed)
            self.assertEqual(client.recover(timeout=2)["request"], request)

    def test_revision_goals_and_preview_cleanup(self):
        with Client(self.binary) as client:
            self.assertNotIn("--reference", client._process.args)
            goals = [{"kind": "fixture"}]
            commands = [{"command": "fixture"}]
            applied = client.apply(commands, goals)
            self.assertEqual(client.revision, 17)
            self.assertEqual(applied["request"]["commands"][-1], {"command": "check_goals", "goals": goals})
            self.assertEqual(len(commands), 1)
            self.assertTrue(applied["request"]["request_id"])
            with client.prepare([]) as preview:
                self.assertEqual(preview.result["request"]["commands"], [])
                self.assertEqual(preview.token, "opaque-token")
                self.assertEqual(preview.inspect()["request"]["command"], "inspect_preview")
            self.assertTrue(preview._consumed)
            with client.prepare([]) as committed:
                committed.commit()
            self.assertEqual(client.revision, 18)
            with self.assertRaises(RuntimeError):
                committed.commit()

    def test_preview_local_rejections_preserve_live_tokens(self):
        with Client(self.binary) as client:
            committed = client.prepare([])
            discarded = client.prepare([])
            client.timeout = .02
            with self.assertRaises(RequestTimeout):
                client.call({"command": "slow"})
            for preview, action in ((committed, committed.commit), (discarded, discarded.discard)):
                with self.assertRaises(RuntimeError):
                    action()
                self.assertFalse(preview._consumed)
            client.recover(timeout=2)
            client.timeout = 60
            token = committed.token
            committed.token = "x" * 1048576
            with self.assertRaises(ValueError):
                committed.commit()
            self.assertFalse(committed._consumed)
            self.assertIsNone(client.pending_request)
            committed.token = token
            committed.commit()
            discarded.discard()
            self.assertTrue(committed._consumed)
            self.assertTrue(discarded._consumed)

    def test_preview_sent_timeout_conservatively_consumes_token(self):
        with Client(self.binary) as client:
            previews = [client.prepare([]), client.prepare([])]
            client.timeout = .02
            for preview, action in ((previews[0], previews[0].commit), (previews[1], previews[1].discard)):
                preview.token = "slow-token"
                with self.assertRaises(RequestTimeout):
                    action()
                self.assertTrue(preview._consumed)
                client.recover(timeout=2)
                with self.assertRaises(RuntimeError):
                    action()

    def test_close_is_idempotent_after_child_death(self):
        client = Client(self.binary)
        client._process.kill()
        client._process.wait()
        client.close()
        client.close()
        with self.assertRaisesRegex(ValueError, "original"):
            with Client(self.binary) as dying:
                dying._process.kill()
                dying._process.wait()
                raise ValueError("original")

    def test_nonfinite_and_oversized_requests_are_not_sent(self):
        with Client(self.binary) as client:
            for value in (float("nan"), float("inf"), -float("inf")):
                with self.assertRaises(ValueError):
                    client.call({"command": "x", "value": value})
            with self.assertRaises(ValueError):
                client.call({"command": "x", "value": "a" * 1048576})
            self.assertIsNone(client.pending_request)
            self.assertEqual(client.inspect()["revision"], 0)


if __name__ == "__main__":
    unittest.main()
