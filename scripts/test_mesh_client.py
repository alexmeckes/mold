#!/usr/bin/env python3
"""Focused SDK transport tests; no GPU or live kernel required."""
import pathlib
import sys
import tempfile
import textwrap
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "sdk" / "python"))
from mesh_kernel import Client, KernelError, RequestTimeout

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
    if command in ('precise_begin','precise_load') and request.get('slow'): time.sleep(.2)
    if command in ('commit','discard') and request.get('token')=='slow-token': time.sleep(.2)
    if command=='bad' or request.get('reject'):
        print(json.dumps({'ok':False,'error':'expected rejection','diagnostic':{'code':'fixture'},'revision':revision}),flush=True)
        continue
    result={'revision':revision,'request':request}
    if command in ('precise_begin','precise_load'): geometry='precise'
    if command=='describe_operation':
        result={'geometry':geometry,'operation':request['operation'],'request_count':request_count}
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
        result={'current_revision':revision,'receipt':{'revision':revision}}
    print(json.dumps({'ok':True,'result':result}),flush=True)
'''


class ClientTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.binary = pathlib.Path(self.directory.name) / "fake-kernel"
        self.binary.write_text(textwrap.dedent(FAKE))
        self.binary.chmod(0o755)

    def tearDown(self):
        self.directory.cleanup()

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

    def test_discovery_cache_refreshes_after_precise_document_transition(self):
        for command in ("precise_begin", "precise_load"):
            for delayed in (False, True):
                with self.subTest(command=command, delayed=delayed), Client(self.binary) as client:
                    before = client.describe_operation("subdivide")
                    self.assertEqual(client.describe_operation("subdivide"), before)
                    request = {"command": command, "slow": delayed}
                    if delayed:
                        client.timeout = .02
                        with self.assertRaises(RequestTimeout):
                            client.call(request)
                        client.recover(timeout=2)
                        client.timeout = 60
                    else:
                        client.call(request)
                    after = client.describe_operation("subdivide")
                    self.assertEqual(before["geometry"], "ordinary")
                    self.assertEqual(after["geometry"], "precise")
                    self.assertEqual(after["request_count"], 3)
                    self.assertEqual(client.describe_operation("subdivide"), after)

    def test_rejected_precise_transition_preserves_discovery_cache(self):
        for command in ("precise_begin", "precise_load"):
            with self.subTest(command=command), Client(self.binary) as client:
                before = client.describe_operation("subdivide")
                with self.assertRaises(KernelError):
                    client.call({"command": command, "reject": True})
                self.assertEqual(client.describe_operation("subdivide"), before)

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
