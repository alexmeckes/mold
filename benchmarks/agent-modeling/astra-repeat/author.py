"""Local stopwatch and execution recorder shared by both contestant arms."""
import ast
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import time
import tokenize

HERE = Path(__file__).resolve().parent
BLENDER = "/Applications/Blender.app/Contents/MacOS/Blender"


def record(**fields):
    with (HERE / "events.jsonl").open("a") as log:
        print(json.dumps(dict(time_ns=time.time_ns(), **fields)), file=log)


def main():
    action, stage = sys.argv[1:]
    if stage not in ("first", "second") or action not in ("start", "run", "finish"):
        raise SystemExit("author.py start|run|finish first|second")
    spec = HERE / (stage + ".json")
    if not spec.is_file():
        raise SystemExit("stage unavailable")
    tool = (HERE / "arm.txt").read_text().strip()
    out = HERE / stage
    if action == "start":
        out.mkdir()
        record(stage=stage, event="start")
        print(spec.read_text())
        return
    if not out.is_dir() or (out / "manifest.json").exists():
        raise SystemExit("stage must be open")
    script = HERE / (stage + ".py")
    if action == "run":
        command = ([sys.executable, str(script)] if tool == "kernel" else
                   [BLENDER, "--background", "--factory-startup", "--disable-autoexec",
                    "--python-exit-code", "1", "--python", str(script)])
        record(stage=stage, event="attempt", source_sha256=sha(script))
        result = subprocess.run(command, cwd=HERE)
        record(stage=stage, event="exit", code=result.returncode)
        raise SystemExit(result.returncode)
    source = script.read_bytes()
    ast.parse(source)
    # These are source tokens, independent of model billing or context.
    count = sum(t.type not in (tokenize.ENCODING, tokenize.ENDMARKER, tokenize.NL,
                               tokenize.NEWLINE, tokenize.COMMENT, tokenize.INDENT,
                               tokenize.DEDENT) for t in tokenize.tokenize(io.BytesIO(source).readline))
    ext = ".blend" if tool == "blender" else ".native.json"
    digest = {}
    for name in json.loads(spec.read_text()):
        path = out / (name + ext)
        if path.is_file():
            digest[path.name] = sha(path)
    with (out / "manifest.json").open("x") as f:
        json.dump(dict(files=digest, script_sha256=sha(script), script_bytes=len(source),
                       python_source_tokens=count), f, indent=2)
    record(stage=stage, event="finish", files=len(digest))
    print("sealed", sorted(digest))


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


if __name__ == "__main__":
    main()
