"""Verified native delivery using the standard-library mesh_kernel client.

See delivery.md. No modeling, retries, baking, or executor fallback occurs here.
"""
import hashlib
import json
import math
from pathlib import Path
import struct

from .mesh_kernel import Client


class DeliveryError(RuntimeError):
    """Delivery failed; directory contains failure.json and any partial outputs."""

    def __init__(self, directory, cause):
        self.directory = Path(directory)
        super().__init__(f"Delivery failed in {self.directory}: {cause}")


def _hash(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _fingerprint(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                     allow_nan=False).encode()).hexdigest()


def _json(path, value):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(value, stream, indent=2, allow_nan=False)
        stream.write("\n")


def _snapshot(client, kind):
    if kind == "document":
        report = client.inspect()
        return report["revision"], report["mesh"]
    report = client.call({"command": "asset_assemble"})
    return report["revision"], report["assembly"]


def _asset_measurements(assembly, glb):
    # The native exporter writes one named mesh per source part. Read counts
    # from its actual primitive accessors, including triangulated hole faces.
    with glb.open("rb") as stream:
        header = stream.read(20)
        if header[:4] != b"glTF" or header[16:20] != b"JSON":
            raise ValueError("Unexpected native GLB header")
        document = json.loads(stream.read(struct.unpack_from("<I", header, 12)[0]))
    triangles = {}
    for mesh in document["meshes"]:
        count = 0
        for primitive in mesh["primitives"]:
            if primitive.get("mode", 4) != 4:
                raise ValueError("Native GLB primitive is not triangles")
            accessor = primitive.get("indices", primitive["attributes"]["POSITION"])
            vertices = document["accessors"][accessor]["count"]
            if vertices % 3:
                raise ValueError("Native triangle primitive count is not divisible by three")
            count += vertices // 3
        triangles[mesh["name"]] = count
    instances = []
    low, high = [math.inf] * 3, [-math.inf] * 3
    for instance in assembly["instances"]:
        part = assembly["parts"][instance["part"]]
        frame = instance["frame"]
        points = part["mesh"]["vertices"].values()
        lo, hi = [math.inf] * 3, [-math.inf] * 3
        for point in points:
            placed = [frame["translation"][i] + sum(frame["rotation"][i][j] * point[j]
                      for j in range(3)) for i in range(3)]
            lo = [min(lo[i], placed[i]) for i in range(3)]
            hi = [max(hi[i], placed[i]) for i in range(3)]
        if not all(math.isfinite(v) for v in lo + hi):
            raise ValueError("Empty or non-finite assembled source")
        low = [min(low[i], lo[i]) for i in range(3)]
        high = [max(high[i], hi[i]) for i in range(3)]
        instances.append({"name": instance["name"], "part": instance["part"],
                          "bounds": {"min": lo, "max": hi},
                          "triangles": triangles[instance["part"]]})
    if not instances:
        raise ValueError("Asset delivery requires a drawn instance")
    return {"coordinate_system": "native Z-up metres",
            "bounds_method": "Python f64 transform of native resolved frames and source vertices",
            "bounds": {"min": low, "max": high},
            "drawn_triangles": sum(item["triangles"] for item in instances),
            "instances": instances}


def deliver(client, directory, *, kind="document", format="glb",
            metres_per_model_unit=None, staged_export=False):
    """Save, reopen in a fresh identical executor, compare, and publish evidence.

    directory must not exist; its parent must exist. kind is document or asset.
    Ordinary OBJ requires an explicit positive metres_per_model_unit. GLB uses
    native metres (no scale argument). Assets support native GLB only.
    Success returns JSON-compatible evidence and writes directory/verified/.
    Failure raises DeliveryError and retains bounded diagnostics/partial files.
    staged_export=True publishes the compared second-process export bytes.
    The caller must keep the live client idle during this call.
    """
    if kind not in ("document", "asset") or format not in ("obj", "glb"):
        raise ValueError("kind must be document or asset; format must be obj or glb")
    if kind == "asset" and format != "glb":
        raise ValueError("Native assets export GLB; asset OBJ is unsupported")
    if format == "obj":
        if (isinstance(metres_per_model_unit, bool) or
                not isinstance(metres_per_model_unit, (int, float)) or
                not math.isfinite(metres_per_model_unit) or metres_per_model_unit <= 0):
            raise ValueError("OBJ requires explicit positive finite metres_per_model_unit")
    elif metres_per_model_unit is not None:
        raise ValueError("GLB uses native metres; omit metres_per_model_unit")
    if client.pending_request is not None:
        raise RuntimeError("Recover the pending client response before delivery")
    binary = Path(client.binary).resolve(strict=True)
    binary_hash = _hash(binary)
    reference = client.reference
    directory = Path(directory).absolute()
    directory.mkdir(exist_ok=False)
    stage = directory / ".partial"
    stage.mkdir()
    step = "inspect"
    try:
        capabilities = client.call({"command": "capabilities"})
        revision, geometry = _snapshot(client, kind)
        asset_inspection = client.call({"command": "asset_inspect"}) if kind == "asset" and staged_export else None
        native = stage / "model.mesh"
        exported = stage / f"model.{format}"
        reproduced = stage / f"reopened.{format}"
        prefix = "asset_" if kind == "asset" else ""
        step = "save"
        client.call({"command": prefix + "save", "path": str(native)})
        export_request = {"command": prefix + ("export_glb" if format == "glb" else "export_obj")}
        if format == "obj":
            export_request.update(triangulated=True, units="metres",
                                  metres_per_model_unit=metres_per_model_unit)
        step = "export"
        client.call(dict(export_request, path=str(exported)))
        if _snapshot(client, kind) != (revision, geometry):
            raise ValueError("Live document changed during delivery")
        if _hash(binary) != binary_hash:
            raise ValueError("Client binary changed before reopening")
        step = "reopen"
        with Client(binary, reference=reference, timeout=client.timeout) as reopened:
            reopened_capabilities = reopened.call({"command": "capabilities"})
            if any(capabilities.get(key) != reopened_capabilities.get(key)
                   for key in ("backend", "adapter")):
                raise ValueError("Fresh process selected a different backend/adapter")
            base = reopened.inspect()["revision"]
            reopened.call({"command": prefix + "load", "path": str(native),
                           "expected_revision": base})
            loaded_capabilities = reopened.call({"command": "capabilities"})
            if any(capabilities.get(key) != loaded_capabilities.get(key)
                   for key in ("backend", "adapter")):
                raise ValueError("Reopened document selected a different backend/adapter")
            step = "compare native geometry"
            if _snapshot(reopened, kind) != (revision, geometry):
                raise ValueError("Reopened native geometry/revision differs")
            if asset_inspection is not None and _fingerprint(reopened.call({"command": "asset_inspect"})) != _fingerprint(asset_inspection):
                raise ValueError("Reopened asset identity or retained definitions differ")
            step = "re-export"
            reopened.call(dict(export_request, path=str(reproduced)))
        step = "compare export bytes"
        export_hash = _hash(exported)
        if export_hash != _hash(reproduced):
            raise ValueError("Native reopen did not reproduce identical export bytes")
        if _hash(binary) != binary_hash:
            raise ValueError("Client binary changed during verification")
        if staged_export:
            reproduced.replace(exported)
        else:
            reproduced.unlink()
        measurements = (_asset_measurements(geometry, exported) if kind == "asset" else
                        {key: geometry[key] for key in
                         ("bounds", "vertices", "edges", "faces", "triangles", "components",
                          "boundary_edges", "euler_characteristic", "surface_area", "signed_volume")})
        final = directory / "verified"
        evidence = {"ok": True, "kind": kind, "format": format,
                    "binary": str(binary), "binary_sha256": binary_hash,
                    "backend": capabilities.get("backend"), "adapter": capabilities.get("adapter"),
                    "reference_explicit": reference, "revision": revision,
                    "native_geometry_equal": True, "reproducible_export_bytes": True,
                    "geometry_sha256": _fingerprint(geometry),
                    "native_sha256": _hash(native), "export_sha256": export_hash,
                    "units": "metres", "metres_per_model_unit":
                    metres_per_model_unit if format == "obj" else 1.0,
                    "measurements": measurements,
                    "paths": {"native": str(final / native.name),
                              "export": str(final / exported.name),
                              "evidence": str(final / "evidence.json")}}
        if staged_export:
            evidence["submitted_export_from_second_fresh_process"] = True
        if asset_inspection is not None:
            evidence["asset_inspection"] = {
                "asset_id": asset_inspection["asset_id"], "revision": asset_inspection["revision"],
                "parameters": asset_inspection["parametric"]["parameters"] if asset_inspection["parametric"] else {},
                "retained_inspection_sha256": _fingerprint(asset_inspection),
                "digest_scope": "complete_asset_inspect_report",
                "parametric_sha256": _fingerprint(asset_inspection["parametric"]),
                "part_count": len(asset_inspection["parts"]),
                "instance_count": len(asset_inspection["instances"]),
                "parts": {name: {key: part[key] for key in
                                  ("document_id", "revision", "vertices", "edges", "faces")}
                          | {"program_sha256": _fingerprint(part["program"])}
                          for name, part in asset_inspection["parts"].items()}}
        if kind == "document":
            evidence["measurements"]["coordinate_system"] = "native Z-up model units"
            evidence["measurements"]["boundary_loop_count"] = len(geometry["boundary_loops"])
        _json(stage / "evidence.json", evidence)
        stage.rename(final)
        return evidence
    except Exception as error:
        failure = {"ok": False, "step": step, "error_type": type(error).__name__,
                   "error": str(error), "partial_directory": str(stage),
                   "pending_request": client.pending_request}
        try:
            _json(directory / "failure.json", failure)
        except OSError:
            pass
        raise DeliveryError(directory, error) from error


def _main():
    """Explicit native parameter revision followed by the same verified delivery."""
    import argparse
    import sys
    import uuid

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--reference", action="store_true", help="Explicit CPU reference; default is GPU")
    parser.add_argument("--kind", choices=("document", "asset"), required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--format", choices=("obj", "glb"), default="glb")
    parser.add_argument("--metres-per-model-unit", type=float)
    parser.add_argument("--set", action="append", default=[], metavar="NAME=VALUE")
    options = parser.parse_args()
    try:
        values = {}
        for assignment in options.set:
            name, separator, value = assignment.partition("=")
            if not separator or not name or name in values:
                raise ValueError("Each --set must have a distinct nonempty NAME=VALUE")
            values[name] = float(value)
            if not math.isfinite(values[name]):
                raise ValueError("Parameter values must be finite")
        with Client(options.binary, reference=options.reference) as client:
            prefix = "asset_" if options.kind == "asset" else ""
            client.call({"command": prefix + "load", "path": str(options.source.absolute()),
                         "expected_revision": client.inspect()["revision"]})
            if values:
                revision, _ = _snapshot(client, options.kind)
                command = "set_asset_parameters" if prefix else "set_parameters"
                client.call({"command": prefix + "apply", "expected_revision": revision,
                             "request_id": str(uuid.uuid4()),
                             "commands": [{"command": command, "values": values}]})
            result = deliver(client, options.out, kind=options.kind, format=options.format,
                             metres_per_model_unit=options.metres_per_model_unit)
        print(json.dumps(result, separators=(",", ":"), allow_nan=False))
        return 0
    except Exception as error:
        print(json.dumps({"ok": False, "error_type": type(error).__name__, "error": str(error)}),
              file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(_main())
