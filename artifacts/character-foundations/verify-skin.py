#!/usr/bin/env python3
"""Reproducible CPU-derived skin acceptance against a frozen CLI/native cage.

Requires --out to be fresh. Uses reference explicitly; does not claim GPU skinning.
Khronos validation uses an existing JS package, never installs dependencies.
"""
import argparse
import copy
import hashlib
import gzip
import importlib.util
import json
import math
from pathlib import Path
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("geometry_check", ROOT / "scripts/check.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
IDENTITY = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def frame(translation=(0., 0., 0.), angle=0.):
    c, s = f32(math.cos(angle)), f32(math.sin(angle))
    return dict(translation=list(map(f32, translation)), rotation=[[1., 0., 0.], [0., c, -s], [0., s, c]])


def canonical_rotation(rotation):
    # Independent nearest-quaternion oracle: dominant eigenvector of Davenport's
    # symmetric 4x4 matrix, rather than the engine's matrix-trace branch formula.
    r = [[f32(value) for value in row] for row in rotation]
    k = [[r[0][0]-r[1][1]-r[2][2], r[0][1]+r[1][0], r[0][2]+r[2][0], r[2][1]-r[1][2]],
         [r[0][1]+r[1][0], -r[0][0]+r[1][1]-r[2][2], r[1][2]+r[2][1], r[0][2]-r[2][0]],
         [r[0][2]+r[2][0], r[1][2]+r[2][1], -r[0][0]-r[1][1]+r[2][2], r[1][0]-r[0][1]],
         [r[2][1]-r[1][2], r[0][2]-r[2][0], r[1][0]-r[0][1], r[0][0]+r[1][1]+r[2][2]]]
    q = [0., 0., 0., 0.]
    q[max(range(4), key=lambda i: k[i][i])] = 1.
    for _ in range(48):
        q = [sum(k[i][j]*q[j] for j in range(4)) + 3.*q[i] for i in range(4)]
        length = math.sqrt(sum(value*value for value in q))
        q = [value/length for value in q]
    return quaternion_frame(dict(rotation=list(map(f32, q))))["rotation"]


def matrix(frame, canonical=False):
    rotation = canonical_rotation(frame["rotation"]) if canonical else frame["rotation"]
    return [list(rotation[i]) + [frame["translation"][i]] for i in range(3)] + [[0., 0., 0., 1.]]


def mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def point(a, p):
    return [sum(a[i][k] * p[k] for k in range(3)) + a[i][3] for i in range(3)]


def inverse(a):
    # Independent Gauss-Jordan inversion also covers quaternion representation
    # roundoff; a transpose would retain a small scale error.
    rows = [list(a[i]) + [float(i == j) for j in range(4)] for i in range(4)]
    for col in range(4):
        pivot = max(range(col, 4), key=lambda i: abs(rows[i][col]))
        rows[col], rows[pivot] = rows[pivot], rows[col]
        divisor = rows[col][col]
        assert abs(divisor) > 1e-20
        rows[col] = [value/divisor for value in rows[col]]
        for i in range(4):
            if i != col:
                factor = rows[i][col]
                rows[i] = [a-factor*b for a, b in zip(rows[i], rows[col])]
    return [row[4:] for row in rows]


def worlds(bones, local):
    result = []
    for i, bone in enumerate(bones):
        m = matrix(local[i] if local else bone["rest_local"], canonical=True)
        result.append(m if bone["parent"] is None else mul(result[bone["parent"]], m))
    return result


def oracle(mesh, definition, pose):
    ordered = [list(map(f32, mesh["vertices"][k])) for k in sorted(mesh["vertices"], key=int)]
    rest = worlds(definition["bones"], [])
    posed = worlds(definition["bones"], pose.get("local_transforms", []))
    transforms = [mul(a, inverse(b)) for a, b in zip(posed, rest)]
    delta = [[0., 0., 0.] for _ in ordered]
    for target in definition["morph_targets"]:
        weight = pose.get("morph_weights", {}).get(target["name"], 0.)
        for d in target["deltas"]:
            for k in range(3):
                delta[d["vertex"]][k] += d["offset"][k] * weight
    result = []
    for i, p in enumerate(ordered):
        p = [p[k] + delta[i][k] for k in range(3)]
        out = [0., 0., 0.]
        for influence in definition["weights"][i]:
            q = point(transforms[influence["bone"]], p)
            for k in range(3):
                out[k] += influence["weight"] * q[k]
        result.append(out)
    return result


def error(a, b):
    assert len(a) == len(b)
    return max((math.dist(p, q) for p, q in zip(a, b)), default=0.)


def smooth(t):
    t = min(1., max(0., t))
    return t * t * (3. - 2. * t)


def weights_for(p):
    shoulder = 1. - smooth((p[2] + .7) / .65)
    head = smooth((p[2] - .1) / .75)
    neck = max(0., 1. - shoulder - head)
    return [dict(bone=i, weight=w) for i, w in enumerate([shoulder, neck, head]) if w > 0.]


def decode_glb(path):
    data = path.read_bytes()
    assert data[:4] == b"glTF" and struct.unpack_from("<II", data, 4) == (2, len(data))
    length, kind = struct.unpack_from("<II", data, 12)
    assert kind == 0x4E4F534A
    root = json.loads(data[20:20+length])
    offset = 20 + length
    count, kind = struct.unpack_from("<II", data, offset)
    assert kind == 0x004E4942
    binary = data[offset+8:offset+8+count]
    assert root["buffers"][0]["byteLength"] <= len(binary)

    def accessor(index):
        item = root["accessors"][index]
        view = root["bufferViews"][item["bufferView"]]
        size = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[item["type"]]
        code, width = {5126: ("f", 4), 5123: ("H", 2), 5125: ("I", 4)}[item["componentType"]]
        start = view.get("byteOffset", 0) + item.get("byteOffset", 0)
        stride = view.get("byteStride", width * size)
        return [list(struct.unpack_from("<" + code * size, binary, start + i * stride)) for i in range(item["count"])]
    return root, accessor


def quaternion_frame(node):
    x, y, z, w = node.get("rotation", [0., 0., 0., 1.])
    return dict(translation=node.get("translation", [0., 0., 0.]), rotation=[
        [1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
        [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)],
        [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]])


def audit_glb(path, mesh, definition, posed, pose):
    root, accessor = decode_glb(path)
    skin = root["skins"][0]
    assert len(skin["joints"]) == len(definition["bones"])
    matrices = accessor(skin["inverseBindMatrices"])
    inverse_binds = [[[raw[j*4+i] for j in range(4)] for i in range(4)] for raw in matrices]
    rest = worlds(definition["bones"], [])
    inverse_error = max(abs(actual[i][j]-expected[i][j]) for actual, expected in zip(inverse_binds, map(inverse, rest)) for i in range(4) for j in range(4))
    assert inverse_error < 2e-6, inverse_error
    nodes = copy.deepcopy(root["nodes"])
    morph_weights = list(root["meshes"][0].get("weights", []))
    assert len(root["animations"]) == 1
    animation = root["animations"][0]
    for channel in animation["channels"]:
        sampler = animation["samplers"][channel["sampler"]]
        assert sampler["interpolation"] == "STEP"
        values = accessor(sampler["output"])
        target = channel["target"]
        if target["path"] == "weights":
            morph_weights = [v[0] for v in values[-len(morph_weights):]]
        else:
            nodes[target["node"]][target["path"]] = values[-1]
    parents = {child: parent for parent, node in enumerate(nodes) for child in node.get("children", [])}
    node_worlds = {}
    def node_world(i):
        if i not in node_worlds:
            local = matrix(quaternion_frame(nodes[i]))
            node_worlds[i] = mul(node_world(parents[i]), local) if i in parents else local
        return node_worlds[i]
    joint_worlds = [node_world(i) for i in skin["joints"]]
    transforms = [mul(a, b) for a, b in zip(joint_worlds, inverse_binds)]
    ordered = [list(map(f32, mesh["vertices"][key])) for key in sorted(mesh["vertices"], key=int)]
    lookup = {tuple(p): i for i, p in enumerate(ordered)}
    assert len(lookup) == len(ordered), "independent GLB correspondence requires unique positions"
    morph_lookup = [{d["vertex"]: d["offset"] for d in m["deltas"]} for m in definition["morph_targets"]]
    biggest, corner_count = 0., 0
    for primitive in root["meshes"][0]["primitives"]:
        attrs = primitive["attributes"]
        positions, joints, weights = (accessor(attrs[name]) for name in ["POSITION", "JOINTS_0", "WEIGHTS_0"])
        targets = [accessor(t["POSITION"]) for t in primitive["targets"]]
        for corner, (p, js, ws) in enumerate(zip(positions, joints, weights)):
            vertex = lookup[tuple(p)]
            expected_set = definition["weights"][vertex]
            assert abs(sum(ws)-1.) < 1e-6
            for k, influence in enumerate(expected_set):
                assert js[k] == influence["bone"] and abs(ws[k]-influence["weight"]) < 1e-7
            p = list(p)
            for mi, target in enumerate(targets):
                assert math.dist(target[corner], morph_lookup[mi].get(vertex, [0., 0., 0.])) < 1e-8
                for k in range(3):
                    p[k] += target[corner][k] * morph_weights[mi]
            actual = [0., 0., 0.]
            for bone, weight in zip(js, ws):
                q = point(transforms[bone], p)
                for k in range(3):
                    actual[k] += q[k] * weight
            # glTF scene conversion maps original Z-up (x,y,z) to (x,z,-y).
            expected = [posed[vertex][0], posed[vertex][2], -posed[vertex][1]]
            biggest = max(biggest, math.dist(actual, expected))
            corner_count += 1
    assert biggest < 6e-6, biggest
    return dict(corners=corner_count, inverse_bind_error=inverse_error, maximum_exported_pose_error=biggest,
                joint_count=len(skin["joints"]), morph_count=len(morph_lookup), animation_channels=len(animation["channels"]))


def validate_glb(path, out, package):
    script = """const fs=require('fs');const validator=require(process.argv[1]);
validator.validateBytes(new Uint8Array(fs.readFileSync(process.argv[2])),{uri:'character.glb'}).then(r=>{fs.writeFileSync(process.argv[3],JSON.stringify(r,null,2));process.exitCode=r.issues.numErrors?1:0;}).catch(e=>{console.error(e);process.exitCode=1;});"""
    subprocess.run(["node", "-e", script, str(package), str(path), str(out / "gltf-validation.json")], check=True)
    return json.loads((out / "gltf-validation.json").read_text())["issues"]


def obj_snapshot(path, result):
    with path.open("w") as out:
        out.write("# CPU-derived posed snapshot; editable cage retained separately\no posed_character\n")
        for p in result["positions"]:
            out.write("v " + " ".join(map(str, p)) + "\n")
        for tri in result["corner_uvs"]:
            for uv in tri:
                out.write("vt " + " ".join(map(str, uv)) + "\n")
        for i, tri in enumerate(result["triangles"]):
            out.write("f " + " ".join(f"{v+1}/{i*3+k+1}" for k, v in enumerate(tri)) + "\n")


def run(args, out, report):
    client = check.Client(args.binary, out, reference=True, response_timeout=180)
    try:
        caps = client.call(dict(command="capabilities"))
        assert caps["backend"] == "explicit-reference"
        loaded = client.call(dict(command="load", expected_revision=0, path=str(args.checkpoint)))
        revision = loaded["revision"]
        original = client.call(dict(command="get_mesh"))["mesh"]
        ordered = [list(map(f32, original["vertices"][k])) for k in sorted(original["vertices"], key=int)]
        def call(request, ok=True, expected=None):
            response = client.call(dict(command="character", expected_revision=revision if expected is None else expected, request=request), ok=ok)
            if ok:
                assert response["revision"] == revision and response["executor"] == "cpu-derived-character"
                return response["result"]
            return response
        bones = [dict(name="shoulders", parent=None, rest_local=frame((0., 0., -1.))),
                 dict(name="neck", parent=0, rest_local=frame((0., 0., .7))),
                 dict(name="head", parent=1, rest_local=frame((0., 0., .5)))]
        definition = call(dict(kind="bind", bones=bones, weights=[[dict(bone=0, weight=1.)] for _ in ordered]))["definition"]
        assert definition["version"] == 1
        edits = [dict(vertex=i, influences=weights_for(p)) for i, p in enumerate(ordered)]
        definition = call(dict(kind="edit_weights", definition=definition, edits=edits))["definition"]
        rest = call(dict(kind="pose", definition=definition, pose={}))['deformed']
        rest_error = error(rest["positions"], ordered)
        assert rest_error < 8e-7 and rest["report"]["geometry_valid"], rest["report"]
        deltas = []
        for i, (x, y, z) in enumerate(ordered):
            amount = max(0., 1.-abs(z-.6)/.35) * max(0., 1.-abs(x)/.8) * max(0., min(1., (-y-.1)/.35))
            if amount > .02:
                deltas.append(dict(vertex=i, offset=[0., f32(-.012*amount), f32(.014*amount*abs(x)/.8)]))
        assert deltas, "bust has no sampled smile-region vertices"
        definition = call(dict(kind="set_morph", definition=definition, target=dict(name="smile", deltas=deltas)))["definition"]
        pose = dict(local_transforms=[frame((.012, 0., -1.)), frame((0., 0., .7), .018), frame((0., 0., .5), -.045)], morph_weights=dict(smile=.7))
        # Match the represented f32 scalar input used by the CLI.
        pose["morph_weights"]["smile"] = f32(pose["morph_weights"]["smile"])
        posed = call(dict(kind="pose", definition=definition, pose=pose))["deformed"]
        assert posed["report"]["geometry_valid"], posed["report"]
        oracle_error = error(posed["positions"], oracle(original, definition, pose))
        assert oracle_error < 3e-6, oracle_error
        clips = [dict(name="head_and_smile", keys=[dict(time=0., pose={}), dict(time=1., pose=pose)])]
        definition = call(dict(kind="set_clips", definition=definition, clips=clips))["definition"]
        assert call(dict(kind="sample_clip", definition=definition, name="head_and_smile", time=.5))["deformed"] == rest
        assert call(dict(kind="sample_clip", definition=definition, name="head_and_smile", time=1.))["deformed"] == posed
        call(dict(kind="validate", definition=definition), ok=False, expected=revision+1)
        stale = copy.deepcopy(definition)
        stale["binding"]["rest_fingerprint"] += "stale"
        call(dict(kind="validate", definition=stale), ok=False)
        changed_source = copy.deepcopy(original)
        changed_source["vertices"][sorted(changed_source["vertices"], key=int)[0]][0] += .001
        call(dict(kind="transfer_weights", source=changed_source, source_revision=revision, definition=definition, max_distance=0.), ok=False)
        sidecar = out / "character.skin.json"
        call(dict(kind="save", path=str(sidecar), definition=definition))
        assert call(dict(kind="load", path=str(sidecar)))["definition"] == definition
        transferred = call(dict(kind="transfer_weights", source=original, source_revision=revision, definition=definition, max_distance=0.))["definition"]
        transfer_error = max(abs(next((v["weight"] for v in a if v["bone"] == bone), 0.)-next((v["weight"] for v in b if v["bone"] == bone), 0.)) for a, b in zip(definition["weights"], transferred["weights"]) for bone in range(3))
        assert transfer_error < 2e-6, transfer_error
        assert not transferred["morph_targets"] and not transferred["clips"]
        glb = out / "character.glb"
        call(dict(kind="export_glb", path=str(glb), definition=definition))
        glb_audit = audit_glb(glb, original, definition, posed["positions"], pose)
        validator = validate_glb(glb, out, args.validator)
        assert client.call(dict(command="get_mesh"))["mesh"] == original
        save(out / "posed.json", posed)
        obj_snapshot(out / "posed.obj", posed)
        report.update(source_revision=revision, vertices=len(ordered), triangles=len(posed["triangles"]),
                      rest_error=rest_error, independent_lbs_error=oracle_error, identical_surface_transfer_error=transfer_error,
                      pose_report=posed["report"], source_unchanged=True, glb=glb_audit,
                      validator=dict(errors=validator["numErrors"], warnings=validator["numWarnings"], infos=validator["numInfos"]),
                      backend=caps["backend"], executor="cpu-derived-character", sparse_morph_vertices=len(deltas))
    finally:
        client.close()
    viewer = out / "viewer-session"
    viewer.mkdir()
    client = check.Client(args.binary, viewer, reference=True)
    try:
        client.call(dict(command="import_obj", expected_revision=0, path=str(out / "posed.obj")))
        client.call(dict(command="view", path=str(out / "posed.html")))
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--checkpoint", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--validator", type=Path, default=Path("/tmp/geometry-gltf-check/node_modules/gltf-validator/index.js"))
    args = parser.parse_args()
    args.binary, args.checkpoint, args.validator = args.binary.resolve(), args.checkpoint.resolve(), args.validator.resolve()
    out = args.out.resolve()
    if out.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    out.mkdir(parents=True)
    digest = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    checkpoint_digest = hashlib.sha256(args.checkpoint.read_bytes()).hexdigest()
    report = dict(status="running", binary=str(args.binary), sha256=digest, checkpoint=str(args.checkpoint),
                  checkpoint_sha256=checkpoint_digest, driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest())
    save(out / "report.json", report)
    try:
        run(args, out, report)
        assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest, "binary changed during acceptance"
        assert hashlib.sha256(args.checkpoint.read_bytes()).hexdigest() == checkpoint_digest, "checkpoint changed during acceptance"
        for protocol in out.rglob("protocol.json"):
            protocol.with_suffix(".json.gz").write_bytes(gzip.compress(protocol.read_bytes(), mtime=0))
            protocol.unlink()
        report["status"] = "pass"
    except BaseException as exc:
        report.update(status="fail", error=str(exc))
        raise
    finally:
        save(out / "report.json", report)


if __name__ == "__main__":
    main()
