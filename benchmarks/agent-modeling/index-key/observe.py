#!/usr/bin/env python3
"""Line-for-line JSONL relay for the index key trial; events go to a sidecar."""
import json
from datetime import datetime, timezone
from pathlib import Path
import subprocess
import sys

if sys.argv[1:] != ["run", "--reference"]:
    sys.exit("use ./mesh-cli run --reference")

here = Path(__file__).resolve().parent
hide_inline = (here / "control").is_file()
with subprocess.Popen([here / "engine", *sys.argv[1:]], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE) as child, (here / "events.jsonl").open("a") as trace:
    for raw in sys.stdin.buffer:
        if not raw.strip():
            continue
        child.stdin.write(raw.rstrip(b"\r\n") + b"\n")
        child.stdin.flush()
        reply = child.stdout.readline()
        if not reply:
            sys.exit("engine closed before returning a response")
        received = datetime.now(timezone.utc).isoformat()
        try:
            request = json.loads(raw)
        except ValueError:
            request = None
        response = json.loads(reply)
        diagnostic = response.get("diagnostic", {})
        if hide_inline and diagnostic.get("code") in ("unknown_operation", "unknown_command"):
            if "example_request" in diagnostic:
                del diagnostic["example_request"]
                del diagnostic["example_request_usage"]
                reply = (json.dumps(response, separators=(",", ":"), sort_keys=True) + "\n").encode()
        event = {"received": received, "pid": child.pid, "request": request, "ok": response["ok"]}
        if not response["ok"]:
            event["diagnostic"] = response.get("diagnostic")
        trace.write(json.dumps(event) + "\n")
        trace.flush()
        sys.stdout.buffer.write(reply)
        sys.stdout.buffer.flush()
    child.stdin.close()
    sys.exit(child.wait())
