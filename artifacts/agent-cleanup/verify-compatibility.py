#!/usr/bin/env python3
"""Compare discovery and historical checkpoint behavior with a pre-cleanup binary."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def session(binary, requests):
    result = subprocess.run([str(binary), "run", "--reference"], cwd=ROOT,
                            input="".join(json.dumps(r) + "\n" for r in requests),
                            capture_output=True, text=True, check=True, timeout=120)
    responses = [json.loads(line) for line in result.stdout.splitlines()]
    assert len(responses) == len(requests), result.stderr
    assert all(response["ok"] for response in responses), responses
    return [response["result"] for response in responses]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, default=ROOT / "target/release/mesh-cli")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    before, after = args.before.resolve(), args.after.resolve()
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    report = dict(status="running", before_sha256=sha(before), after_sha256=sha(after))
    try:
        requests = [dict(command="capabilities"), dict(command="schema")]
        old_cap, old_bundle = session(before, requests)
        new_cap, new_bundle = session(after, requests)
        assert new_cap.pop("describe_operation_command") == "describe_operation"
        assert new_cap == old_cap, "existing capability metadata changed"
        request_schema = new_bundle["schemas"]["request"]
        added = [v for v in request_schema["oneOf"]
                 if v["properties"]["command"]["const"] == "describe_operation"]
        assert len(added) == 1
        request_schema["oneOf"].remove(added[0])
        assert new_bundle == old_bundle, "existing schemas or semantic contracts changed"
        report.update(existing_capabilities_exact=True, existing_schemas_contracts_exact=True)
        names = old_cap["operations"]
        descriptions = session(after, [dict(command="describe_operation", operation=n) for n in names])
        for name, description in zip(names, descriptions):
            assert description["operation"] == name
            assert description["contract"] == old_bundle["contracts"][name]
        report["focused_contracts_exact"] = len(descriptions)
        report["response_bytes"] = dict(full_schema=len(json.dumps(old_bundle)), focused={
            d["operation"]: len(json.dumps(d)) for d in descriptions
            if d["operation"] in ["primitive", "extrude", "connected_bevel"]})
        fixtures = [
            "artifacts/modeling-demo/document.json",
            "artifacts/program-revision/document.json",
            "artifacts/shaped-openings-panel-seats/verified/attempt04/document.json",
            "artifacts/connected-edge-finishing/verified/attempt03/document.json",
        ]
        report["native"] = []
        with tempfile.TemporaryDirectory(prefix="geometry-compatibility-") as scratch:
            for index, relative in enumerate(fixtures):
                source = ROOT / relative
                saved = [Path(scratch) / f"{index}-{name}.json" for name in ["before", "after"]]
                responses = []
                for binary, destination in zip([before, after], saved):
                    responses.append(session(binary, [
                        dict(command="load", path=str(source), expected_revision=0),
                        dict(command="get_mesh"), dict(command="history"),
                        dict(command="save", path=str(destination)),
                    ]))
                assert responses[0][1:3] == responses[1][1:3], relative
                assert saved[0].read_bytes() == saved[1].read_bytes(), relative
                report["native"].append(dict(fixture=relative, sha256=sha(source),
                                            mesh_history_exact=True, saved_bytes_exact=True))
        report["status"] = "pass"
    except Exception as error:
        report["status"] = "fail"
        report["error"] = str(error)
        raise
    finally:
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
