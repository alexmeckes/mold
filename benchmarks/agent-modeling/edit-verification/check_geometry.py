"""Check cross-executor revisions against graded native meshes from the author trial."""
import argparse
import json
from pathlib import Path
import sys
import tarfile
import tempfile

from replay import SDK, TRIAL, canonical, changes, digest, prepare

sys.path.insert(0, str(SDK))
import mesh


def accepted_meshes():
    """Read saved meshes, including connectivity and all existing attributes."""
    expected = {}
    with tarfile.open(TRIAL / "results/submissions.tar.xz") as archive:
        for member in archive:
            path = Path(member.name)
            if (len(path.parts) == 4 and path.parts[1] == "b" and
                    path.parts[2] in ("first", "second") and path.name.endswith(".native.json")):
                state = json.load(archive.extractfile(member))["payload"]
                expected[member.name] = canonical(state["content"]["mesh"])
    if len(expected) != 48:
        raise ValueError("Incomplete comparison set")
    return expected


def verify(work, expected, group, binary, first_reference):
    source = work / str(group) / "b/base"
    records = {}
    backends = []
    with tempfile.TemporaryDirectory(dir=work) as temp:
        for stage, name in enumerate(("first", "second"), 1):
            opts = dict(binary=binary, reference=first_reference if stage == 1 else not first_reference)
            out = Path(temp) / name
            guards = mesh.describe_edits(source, **opts)
            reports = mesh.edit_files(source, out, changes(group, stage), expected=guards, **opts)
            with mesh.Client(**opts) as client:
                doc = mesh.ProgramDocument(client)
                facts = client.call(dict(command="capabilities", detail="compact"))
                backends.append({key: facts[key] for key in ("backend", "adapter")})
                for part, report in reports.items():
                    path = out / guards[part]["file"]
                    key = f"{group}/b/{name}/{path.name}"
                    state = doc.load(path)
                    proof = report["verification"]
                    current = client.call({"command": "get_mesh"})["mesh"]
                    if (state["document_id"] != guards[part]["document_id"]
                            or state["revision"] != guards[part]["revision"] + 1
                            or canonical(state["program"]) != report["after_program_sha256"]
                            or any(proof[k] != v for k, v in backends[-1].items())
                            or not proof["obj_topology"]["ok"] or not proof["reproducible_export_bytes"]):
                        raise ValueError("Failed independent reopen " + key)
                    if canonical(current) != expected[key]:
                        raise ValueError("Different mesh from accepted submission " + key)
                    records[key] = dict(mesh=canonical(current), program=report["after_program_sha256"],
                                        obj=proof["export_sha256"])
            source = out
    return backends, records


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    args = p.parse_args()
    binary = args.binary.resolve(strict=True)
    args.out.mkdir()
    expected = accepted_meshes()
    verified = {}
    executors = []
    with tempfile.TemporaryDirectory(dir=args.out) as temp:
        work = Path(temp).resolve()
        prepare(work)
        for group in range(1, 7):
            order, a = verify(work, expected, group, binary, True)
            reverse, b = verify(work, expected, group, binary, False)
            if (a != b or order != reverse[::-1] or order[0] == order[1]
                    or (executors and executors != order)):
                raise ValueError(f"Executor mismatch in pack {group}")
            executors = order
            verified.update(a)
            print(f"Pack {group} matched in both orders", flush=True)
    if verified.keys() != expected.keys():
        raise ValueError("Incomplete independent replay")
    with (args.out / "geometry.json").open("x") as f:
        json.dump(dict(executors=executors, binary=digest(binary.read_bytes()), matches=verified,
                       script=digest(Path(__file__).read_bytes())), f, indent=2, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
