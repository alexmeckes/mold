"""Check an editable game guide bed and shared mounting brackets at their physical stations."""
import argparse
from decimal import Decimal, localcontext
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from verify_environment_cottage import write_view
from verify_local_parts import composed_snapshot

ROT = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
OFFSET = [2, -3, 1]
BASE = [.05, .15, -.18]
I = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
SPACING = 1.5
POSES = [(12., .12), (13.5, -.10)]


def frame(translation, rotation):
    return {"translation": translation, "rotation": rotation}


def literal(value):
    return {"kind": "literal", "value": value}


def setup(resource_kind):
    route = {"kind": "define_clothoid", "start": [0, 0, 0], "start_direction": [1, 0, 0],
             "normal": [0, 0, 1], "length": {"parameter": "length"}, "start_curvature": 0,
             "end_curvature": {"parameter": "exit"}, "segments": 48}
    section = {"kind": "define_profile", "outer": {"kind": "rectangle", "center": [0, 0],
               "size": [.8, .16]}, "holes": []}
    bed = {"kind": "sweep_path_resources", "path": "route", "profile": "stock",
           "up": [0, 0, 1], "station_frames": "analytic_clothoid", "capped": True, "material": 0}
    guide = {"version": 1, "parameters": {"length": {"value": 12, "min": 9, "max": 15},
             "exit": {"value": .12, "min": -.15, "max": .15}}, "steps":
             [{"name": n, "action": a} for n, a in (("route", route), ("stock", section), ("bed", bed))]}
    bracket = {"version": 1, "parameters": {}, "steps":
               [{"name": "block", "action": {"kind": "box", "size": [.12, 1.1, .08]}}]}
    world = frame(OFFSET, ROT)
    pattern = {"name": "brackets", "part": "bracket", "base_frame": frame(BASE, I), "tolerance": 1e-5,
               "pattern": {"kind": "path", "resource": {"part": "guide", "name": "route",
               "kind": resource_kind, "frame": world}, "distribution": {"kind": "spacing",
               "spacing": literal(SPACING)}, "start_margin": literal(0), "end_margin": literal(0),
               "anchor": [0, 0, 0], "source_forward": [1, 0, 0], "source_up": [0, 0, 1],
               "target_up": [0, 0, 1], "orientation": "fixed_up", "roll": literal(0)}}
    return [{"command": "define_part", "name": "guide", "program": guide},
            {"command": "define_part", "name": "bracket", "program": bracket},
            {"command": "set_instances", "instances": [{"name": "track", "part": "guide",
             "placement": {"kind": "frame", "frame": world}}]},
            {"command": "set_patterns", "patterns": [pattern]}]


def expected(length, curvature, distance):
    # Independent termwise integral for a zero-entry-curvature guide.
    with localcontext() as ctx:
        ctx.prec = 65
        s = Decimal.from_float(distance)
        a = Decimal.from_float(curvature)/(2*Decimal.from_float(length))
        angle = a*s*s
        x = s*sum((-1)**n * angle**(2*n) / (math.factorial(2*n)*(4*n+1))
                  for n in range(1, 24)) + s
        y = s*sum((-1)**n * angle**(2*n+1) / (math.factorial(2*n+1)*(4*n+3))
                  for n in range(24))
    # A 90 degree Z rotation places the guide positive X axis on world Y.
    forward = [-math.sin(float(angle)), math.cos(float(angle)), 0.]
    left = [-forward[1], forward[0], 0.]
    station = [OFFSET[0]-float(y), OFFSET[1]+float(x), OFFSET[2]]
    origin = [station[i]+BASE[0]*forward[i]+BASE[1]*left[i]+BASE[2]*I[2][i] for i in range(3)]
    return station, origin, forward


def check_bed(mesh, length, curvature):
    world = {key: [OFFSET[0] - y, OFFSET[1] + x, OFFSET[2] + z]
             for key, (x, y, z) in mesh["vertices"].items()}
    assert len(world) == 49 * 4
    remaining = set(world)
    max_corner = max_heading = 0.
    for i in range(49):
        center, _, forward = expected(length, curvature, length * i / 48)
        left = [-forward[1], forward[0], 0.]
        for height in [-.08, .08]:
            pair = []
            for width in [-.4, .4]:
                target = [center[k] + width * left[k] + height * I[2][k] for k in range(3)]
                closest = min(remaining, key=lambda key: math.dist(world[key], target))
                remaining.remove(closest)
                pair.append(world[closest])
                max_corner = max(max_corner, math.dist(world[closest], target))
            dx, dy = (pair[1][k] - pair[0][k] for k in range(2))
            angle = math.atan2(dx * left[1] - dy * left[0], dx * left[0] + dy * left[1])
            max_heading = max(max_heading, abs(angle))
    assert max_corner <= 2e-6 and max_heading <= 5e-6, (max_corner, max_heading)
    return {"corners": len(world), "max_corner_error_m": max_corner,
            "max_heading_error_rad": max_heading}


def check(client, revision, length, curvature, kind):
    info = client.call({"command": "asset_inspect_path_pattern", "expected_revision": revision,
                        "pattern": "brackets"})
    assert info.get("parameterization") == ("ideal_clothoid_arclength" if kind == "clothoid" else None)
    actual = client.call({"command": "asset_assemble"})["assembly"]
    members = {obj["name"]: obj for obj in actual["instances"]}
    assert len(actual["parts"]) == 2 and len(members) == 1 + len(info["stations"])
    max_position = max_angle = max_station = 0.
    for i, entry in enumerate(info["stations"]):
        assert entry["index"] == i and entry["distance"] == i*SPACING
        point, origin, heading = expected(length, curvature, i*SPACING)
        obj = members[f"brackets[{i}]"]
        assert obj["part"] == "bracket" and obj["frame"] == entry["frame"]
        final = obj["frame"]
        f = [row[0] for row in final["rotation"]]
        max_angle = max(max_angle, abs(math.atan2(f[0]*heading[1]-f[1]*heading[0],
                                                  f[0]*heading[0]+f[1]*heading[1])))
        max_position = max(max_position, math.dist(origin, final["translation"]))
        max_station = max(max_station, math.dist(point, entry["position"]))
    n = len(info["stations"])
    result = {"stations": n, "ideal_station_count": 1+int(length/SPACING),
              "reported_length_m": info["length"], "max_station_position_error_m": max_station,
              "max_bracket_position_error_m": max_position, "max_bracket_heading_error_rad": max_angle,
              "all_ideal_brackets_fit": n == 1+int(length/SPACING) and max_position <= .0005
                                       and max_angle <= math.radians(.1)}
    return actual, result


def main():
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    arg.add_argument("--kind", choices=("path", "clothoid"), required=True)
    args = arg.parse_args()
    binary = args.binary.resolve()
    parent = ROOT/"artifacts/local"
    parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(dir=parent, prefix="game-track-assembly-"))
    print(out, flush=True)
    report = {"kind": args.kind, "cli_sha256": digest(binary), "executors": {}}
    baseline = []
    for reference in (True, False):
        with Client(binary, reference=reference) as c:
            backend = c.call({"command":"capabilities"})["backend"]
            assert reference or "wgpu" in backend
            c.call({"command":"asset_begin", "expected_revision":0})
            scores = []
            original_tie = None
            for index,(length, curvature) in enumerate(POSES):
                cmds = setup(args.kind) if index == 0 else [
                    {"command":"edit_part","part":"guide","commands":[{"command":"set_parameters",
                     "values":{"length":length,"exit":curvature}}]}]
                c.call({"command":"asset_apply","expected_revision":index,"request_id":f"track-{index}",
                        "commands":cmds})
                assembly, score = check(c,index+1,length,curvature,args.kind)
                parts = {name:c.call({"command":"asset_get_mesh","part":name}) for name in ("guide","bracket")}
                score["bed"] = check_bed(parts["guide"]["mesh"], length, curvature)
                tie = parts["bracket"]["mesh"]
                if original_tie is not None:
                    assert_polymesh_f32_exact(tie, original_tie)
                original_tie = tie
                if reference:
                    baseline.append((assembly,parts["guide"]["mesh"],tie))
                else:
                    assert assembly == baseline[index][0]
                    assert_polymesh_f32_exact(parts["guide"]["mesh"],baseline[index][1])
                    assert_polymesh_f32_exact(tie,baseline[index][2])
                scores.append(score)
            with tempfile.TemporaryDirectory(dir=out) as scratch:
                native = Path(scratch)/"game-track.native.json"
                c.call({"command":"asset_save","path":str(native)})
                c.call({"command":"asset_load","expected_revision":2,"path":str(native)})
                reopened,score = check(c,2,*POSES[-1],args.kind)
                for name, part in parts.items():
                    restored = c.call({"command":"asset_get_mesh","part":name})["mesh"]
                    assert_polymesh_f32_exact(restored, part["mesh"])
                score["bed"] = check_bed(parts["guide"]["mesh"], *POSES[-1])
                assert reopened==assembly and score==scores[-1]
            report["executors"][backend] = scores
            if not reference:
                snapshot = composed_snapshot(parts,assembly,backend,2)
                write_view(out/"assembly.html", snapshot, {}, title="Game track and mounting brackets")
    write_json(out/"summary.json",report)
    if args.kind=="clothoid":
        assert all(score["all_ideal_brackets_fit"] for poses in report["executors"].values() for score in poses),out


if __name__ == "__main__":
    main()
