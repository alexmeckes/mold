"""Lean scoped discovery SDK transport tests; no CLI/build required."""
from pathlib import Path
import sys
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "sdk/python"))
from mold._legacy.mesh_kernel import Client

class AssetCommandDiscoveryTests(unittest.TestCase):
    def test_scoped_discovery_transport_and_invalid_scope(self):
        client=Client.__new__(Client)
        calls=[]
        client.call=lambda request: calls.append(request) or {"scope":request.get("scope")}
        for scope in (None,"top_level","transaction","asset_transaction"):
            for detail in (None,"compact","full"):
                client.describe_command("set_patterns",scope=scope,detail=detail)
                expected={"command":"describe_command","command_name":"set_patterns"}
                if scope is not None: expected["scope"]=scope
                if detail is not None: expected["detail"]=detail
                self.assertEqual(calls[-1],expected)
        count=len(calls)
        with self.assertRaises(ValueError):client.describe_command("set_patterns",scope="assets")
        with self.assertRaises(ValueError):client.describe_command("set_patterns",scope="asset_transaction",detail="invalid")
        self.assertEqual(len(calls),count)

if __name__=="__main__":unittest.main()
