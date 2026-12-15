"""Build, edit and independently measure the curved balcony game asset."""
import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh_kernel import Client
from mesh_layout import Assembly
from review_attribute_quality import assert_polymesh_f32_exact, digest, write_json
from verify_environment_cottage import write_view
from verify_local_parts import composed_snapshot

SEED = ROOT / "docs/examples/curved-guardrail/seed-commands.json"
PARTS = ("deck", "handrail", "post")
CURVATURE = 0.1
SPACING = 1.5
RINGS = 49
POSITION_LIMIT = 2e-6
HEADING_LIMIT = 5e-6
CAP_SIZES = {"timber": (.24, .12), "slender": (.08, .08)}


def seed_commands(cap):
    """One canonical timber seed; slender changes only the handrail's local domain."""
    commands = json.loads(SEED.read_text())
    if cap == "slender":
        handrail = next(command["program"] for command in commands
                        if command.get("name") == "handrail")
        steps = {step["name"]: step["action"] for step in handrail["steps"]}
        steps["route"]["start"] = [-3.5, -.5, 0.]
        steps["section"]["outer"]["center"] = [.55, .1]
        steps["section"]["outer"]["size"] = list(CAP_SIZES[cap])
        instances = next(command["instances"] for command in commands
                         if command["command"] == "set_instances")
        handrail_instance = next(obj for obj in instances if obj["name"] == "handrail")
        handrail_instance["placement"]["frame"]["translation"] = [3.5, .5, 1.]
    return commands


def point_on_section(distance, lateral=0., height=0.):
    """Circular reference in model metres, independent of the kernel's path sampler."""
    angle = CURVATURE * distance
    return (
        math.sin(angle) / CURVATURE - lateral * math.sin(angle),
        (1 - math.cos(angle)) / CURVATURE + lateral * math.cos(angle),
        height,
    )


def axis_angle(vector, target):
    cross = (vector[1] * target[2] - vector[2] * target[1],
             vector[2] * target[0] - vector[0] * target[2],
             vector[0] * target[1] - vector[1] * target[0])
    return math.atan2(math.hypot(*cross), sum(a * b for a, b in zip(vector, target)))


def check_corners(mesh, span, center, size, *, frame=None, axis_errors=None):
    """Match original world targets against actual represented instance geometry."""
    vertices = mesh["vertices"]
    if frame is not None:
        rotation, origin = frame["rotation"], frame["translation"]
        vertices = {key: [origin[k] + sum(rotation[k][j] * point[j] for j in range(3))
                          for k in range(3)] for key, point in vertices.items()}
    remaining = set(vertices)
    assert len(remaining) == RINGS * 4
    worst = width_error = up_error = 0.
    for index in range(RINGS):
        distance = span * index / (RINGS - 1)
        ring = {}
        for side in (-0.5, 0.5):
            for end in (-0.5, 0.5):
                point = point_on_section(distance, center[0] + side * size[0], center[1] + end * size[1])
                closest = min(remaining, key=lambda key: math.dist(vertices[key], point))
                worst = max(worst, math.dist(vertices[closest], point))
                ring[side, end] = vertices[closest]
                remaining.remove(closest)
        angle = CURVATURE * distance
        lateral = (-math.sin(angle), math.cos(angle), 0.)
        for end in (-0.5, 0.5):
            vector = [ring[.5, end][k] - ring[-.5, end][k] for k in range(3)]
            width_error = max(width_error, axis_angle(vector, lateral))
        for side in (-0.5, 0.5):
            vector = [ring[side, .5][k] - ring[side, -.5][k] for k in range(3)]
            up_error = max(up_error, axis_angle(vector, (0., 0., 1.)))
    assert worst <= POSITION_LIMIT, worst
    assert max(width_error, up_error) <= HEADING_LIMIT, (width_error, up_error)
    if axis_errors is not None:
        axis_errors.update(width=width_error, up=up_error)
    return worst


@dataclass
class Pose:
    assembly: dict
    parts: dict
    sources: dict
    measurements: dict

    def compare(self, other, *, same_document):
        assert self.assembly == other.assembly
        for name in PARTS:
            assert_polymesh_f32_exact(self.parts[name]["mesh"], other.parts[name]["mesh"])
            if same_document:
                assert self.sources[name] == other.sources[name]


def measure(client, asset, span, *, cap="timber"):
    status = asset.inspect(detail="compact")
    stamp = {"expected_asset_id": status["asset_id"], "expected_revision": status["revision"]}
    sources = {name: asset.inspect_part_program(name, detail="full", **stamp)["source"] for name in PARTS}
    distances = [span, 0., span / 2, span / 2]
    for name in ("deck", "handrail"):
        assert sources[name]["program"]["parameters"]["length"]["value"] == span
        path = asset.inspect_part_path(name, "route", distances=distances,
                                       parameterization="ideal_clothoid_arclength", **stamp)
        assert path["coordinate_space"] == "part_local"
        assert path["document_id"] == sources[name]["document_id"]
        samples = path["report"]["samples"]
        assert [s["distance"] for s in samples] == distances
        for sample, distance in zip(samples, distances):
            expected = point_on_section(distance)
            if cap == "slender" and name == "handrail":
                expected = (expected[0] - 3.5, expected[1] - .5, expected[2])
            assert math.dist(sample["position"], expected) < 1e-12

    assembly = client.call({"command": "asset_assemble"})["assembly"]
    pattern = client.call({"command": "asset_inspect_path_pattern", "expected_revision": status["revision"],
                           "pattern": "uprights"})
    assert pattern["parameterization"] == "ideal_clothoid_arclength"
    count = 1 + int(span / SPACING)
    instances = {obj["name"]: obj for obj in assembly["instances"]}
    assert len(instances) == count + 2 and len(assembly["parts"]) == 3
    assert len(pattern["stations"]) == count
    origin_error = heading_error = top_error = 0.
    for index, station in enumerate(pattern["stations"]):
        distance = index * SPACING
        assert station["distance"] == distance
        assert math.dist(station["position"], point_on_section(distance)) < 1e-12
        obj = instances[f"uprights[{index}]"]
        frame = obj["frame"]
        assert obj["part"] == "post" and frame == station["frame"]
        origin, rotation = frame["translation"], frame["rotation"]
        origin_error = max(origin_error, math.dist(origin, point_on_section(distance, .55, .55)))
        top = [origin[k] + .55 * rotation[k][2] for k in range(3)]
        top_error = max(top_error, math.dist(top, point_on_section(distance, .55, 1.1)))
        angle = CURVATURE * distance
        x, y = rotation[0][0], rotation[1][0]
        turn = math.atan2(x * math.sin(angle) - y * math.cos(angle),
                          x * math.cos(angle) + y * math.sin(angle))
        heading_error = max(heading_error, abs(turn))
    assert max(origin_error, top_error) <= POSITION_LIMIT and heading_error <= HEADING_LIMIT
    parts = {name: client.call({"command": "asset_get_mesh", "part": name}) for name in PARTS}
    rail_axes = {}
    rail_error = check_corners(parts["handrail"]["mesh"], span, (.55, 1.1), CAP_SIZES[cap],
                               frame=instances["handrail"]["frame"], axis_errors=rail_axes)
    measurements = {
        "span_m": span, "bend_rad": CURVATURE * span, "post_count": count, "shared_post_meshes": 1,
        "max_post_origin_error_m": origin_error, "max_post_heading_error_rad": heading_error,
        "max_top_rail_alignment_error_m": top_error,
        "max_deck_corner_error_m": check_corners(parts["deck"]["mesh"], span, (0., 0.), (1.2, .12),
                                                   frame=instances["deck"]["frame"]),
        "max_rail_corner_error_m": rail_error,
        "max_rail_width_axis_error_rad": rail_axes["width"],
        "max_rail_up_axis_error_rad": rail_axes["up"],
    }
    return Pose(assembly, parts, sources, measurements)


def run(binary, out, commands, *, reference, cap="timber"):
    native = out / ("balcony.native.json" if reference else "gpu-temporary.native.json")
    with Client(binary, reference=reference, timeout=120) as client:
        backend = client.call({"command": "capabilities"})["backend"]
        assert reference or "wgpu" in backend
        client.call({"command": "asset_begin", "expected_revision": 0})
        client.call({"command": "asset_apply", "expected_revision": 0, "request_id": "seed-balcony",
                     "commands": commands})
        asset = Assembly(client)
        initial = measure(client, asset, 6., cap=cap)
        asset.set_parameters({"span": 7.5}, request_id="extend-balcony")
        edited = measure(client, asset, 7.5, cap=cap)
        assert_polymesh_f32_exact(initial.parts["post"]["mesh"], edited.parts["post"]["mesh"])
        assert initial.sources["post"] == edited.sources["post"]
        for name in ("deck", "handrail"):
            assert initial.sources[name]["document_id"] == edited.sources[name]["document_id"]
            assert initial.parts[name]["mesh"] != edited.parts[name]["mesh"]
        client.call({"command": "asset_undo", "expected_revision": 2})
        initial.compare(measure(client, asset, 6., cap=cap), same_document=True)
        client.call({"command": "asset_redo", "expected_revision": 3})
        edited.compare(measure(client, asset, 7.5, cap=cap), same_document=True)
        saved = asset.save_compact(native)

    with Client(binary, reference=reference, timeout=120) as client:
        asset = Assembly.open(client, native)
        reopened = measure(client, asset, 7.5, cap=cap)
        assert asset.inspect(detail="compact")["asset_id"] == saved["asset_id"]
        edited.compare(reopened, same_document=True)
    if reference:
        write_json(out / "manifest.json", {
            "save_result": saved, "native_sha256": digest(native),
            "parts": {name: {"document_id": source["document_id"], "part_revision": source["revision"]}
                      for name, source in edited.sources.items()},
            "members": [{"name": obj["name"], "part": obj["part"]} for obj in edited.assembly["instances"]],
            "shared_control": {"name": "span", "initial": 6., "revised": 7.5},
            "cap": cap,
            "handrail_frame": next(obj["frame"] for obj in edited.assembly["instances"]
                                    if obj["name"] == "handrail"),
            "geometry": "Part-local sources, explicit deck/cap placements, fixed-up posts on a 10 m radius arc",
        })
        preview = composed_snapshot(reopened.parts, reopened.assembly, backend, saved["revision"])
        write_view(out / "balcony.html", preview, {}, title="Editable curved balcony")
    else:
        native.unlink()
    return (initial, edited), {"backend": backend, "poses": [initial.measurements, edited.measurements],
                               "native_reload_undo_redo": True, "post_identity_unchanged": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/mesh-cli")
    parser.add_argument("--out", type=Path, help="Fresh output directory")
    parser.add_argument("--reference-only", action="store_true")
    parser.add_argument("--cap", choices=tuple(CAP_SIZES), default="timber")
    args = parser.parse_args()
    if args.out:
        out = args.out
        out.mkdir(parents=True, exist_ok=False)
    else:
        parent = ROOT / "artifacts/local"
        parent.mkdir(parents=True, exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix="curved-balcony-", dir=parent))
    print(out, flush=True)
    commands = seed_commands(args.cap)
    binary = args.binary.resolve()
    baseline, report = run(binary, out, commands, reference=True, cap=args.cap)
    reports = [report]
    if not args.reference_only:
        poses, gpu_report = run(binary, out, commands, reference=False, cap=args.cap)
        for cpu, gpu in zip(baseline, poses):
            cpu.compare(gpu, same_document=False)
        reports.append(gpu_report)
    write_json(out / "summary.json", {
        "cap": args.cap, "cli_sha256": digest(binary), "oracle": "Independent circular formula and bijective swept corner matching",
        "limits": {"position_m": POSITION_LIMIT, "heading_rad": HEADING_LIMIT},
        "executors": reports, "reference_wgpu_equal": len(reports) == 2,
    })
    write_json(out / "seed-commands.json", commands)


if __name__ == "__main__":
    main()
