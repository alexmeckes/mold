"""Thin transport for Rust's quality LOD derivation and gated file export."""
from .mesh_quality import _bounded_json

__all__ = ["derive_quality_lod", "export_quality_lod", "verify_quality_lod_export"]


def _uv_quality_passed(result, requested):
    """Check transport evidence without repeating Rust's UV measurements."""
    report = result.get("uv_quality")
    if requested is None or not result["pipeline"]["accepted"]:
        if report is not None:
            raise ValueError("Unexpected quality LOD UV report")
        return requested is None
    if type(report) is not dict or type(report.get("passed")) is not bool:
        raise ValueError("Missing or invalid quality LOD UV report")
    echoed = report.get("options")
    expected = {**requested, "hotspot_limit": requested.get("hotspot_limit", 16)}
    if type(expected.get("limits")) is dict:
        expected["limits"] = {k: v for k, v in expected["limits"].items() if v is not None}
    if type(echoed) is not dict:
        raise ValueError("Missing quality LOD UV policy")
    echoed = _bounded_json(echoed)
    if type(echoed.get("limits")) is dict:
        echoed["limits"] = {k: v for k, v in echoed["limits"].items() if v is not None}
    if (type(echoed.get("channel")) is not int
            or type(echoed.get("hotspot_limit")) is not int
            or type(echoed.get("texture_size")) is not list
            or any(type(v) is not int for v in echoed["texture_size"])
            or type(echoed.get("limits")) is not dict
            or any(type(v) is bool for v in echoed["limits"].values())
            or echoed != expected):
        raise ValueError("Quality LOD UV policy mismatch")
    if not report["passed"] and ("uv_quality" not in result.get("export_failures", [])
                                  or result.get("export_check") is not None
                                  or result.get("export_fidelity") is not None):
        raise ValueError("Inconsistent quality LOD UV rejection evidence")
    return report["passed"]


def derive_quality_lod(client, options, *, expected_revision):
    """Return Rust's pipeline envelope, including its authoritative acceptance.

    Options are the native ``derive_quality_lod`` options, with explicit limits.
    Geometry, quality gates and protected-attribute decisions belong to Rust.
    Rejections and timeouts propagate without retrying or publishing a mesh.
    """
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64 - 1:
        raise ValueError("expected_revision must be a u64 Python integer")
    if type(options) is not dict:
        raise ValueError("options must be a native quality LOD options dictionary")
    request = _bounded_json({"command": "derive_quality_lod",
                             "expected_revision": expected_revision, "options": options})
    response = client.call(request)
    if (type(response) is not dict or response.get("backend") != "cpu-asset-derivation"
            or type(response.get("revision")) is not int
            or response["revision"] != expected_revision
            or type(response.get("document_id")) is not str or not response["document_id"]
            or response.get("read_only") is not True or response.get("published") is not False):
        raise ValueError("Invalid quality LOD derivation envelope")
    result = response.get("result")
    if (type(result) is not dict or type(result.get("accepted")) is not bool
            or type(result.get("status")) is not str or not result["status"]):
        raise ValueError("Invalid quality LOD derivation result")
    return response


def export_quality_lod(client, path, options, *, expected_revision, texture_files=None):
    """Ask Rust to derive, accept, check and write a GLB without editing the source.

    ``options`` is the native {pipeline, export, optional uv_quality} dictionary. Rust owns every
    geometry and file decision; failures propagate without retries or Python IO.
    ``texture_files`` maps exact authored texture URIs to local PNG paths.
    """
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64 - 1:
        raise ValueError("expected_revision must be a u64 Python integer")
    if type(path) is not str or not path:
        raise ValueError("path must be a nonempty string")
    if type(options) is not dict:
        raise ValueError("options must be a native quality LOD export dictionary")
    payload = {"command": "export_quality_lod", "path": path,
               "expected_revision": expected_revision, "options": options}
    if texture_files is not None:
        if (type(texture_files) is not dict
                or any(type(uri) is not str or not uri or type(local) is not str or not local
                       for uri, local in texture_files.items())):
            raise ValueError("texture_files must map nonempty URI strings to local path strings")
        payload["texture_files"] = texture_files
    request = _bounded_json(payload)
    requested_uv = _bounded_json(request["options"].get("uv_quality"))
    response = client.call(request)
    if (type(response) is not dict or response.get("backend") != "cpu-asset-derivation"
            or type(response.get("revision")) is not int
            or response["revision"] != expected_revision
            or type(response.get("document_id")) is not str or not response["document_id"]
            or response.get("document_changed") is not False
            or type(response.get("exported")) is not bool
            or type(response.get("bytes_written")) is not int or response["bytes_written"] < 0):
        raise ValueError("Invalid quality LOD export envelope")
    result = response.get("result")
    if (type(result) is not dict or type(result.get("ready")) is not bool
            or type(result.get("pipeline")) is not dict
            or type(result["pipeline"].get("accepted")) is not bool
            or result.get("export_check") is not None and type(result["export_check"]) is not dict
            or result.get("export_fidelity") is not None and type(result["export_fidelity"]) is not dict):
        raise ValueError("Invalid quality LOD export result")
    uv_passed = _uv_quality_passed(result, requested_uv)
    if response["exported"] and (not uv_passed or "uv_quality" in result.get("export_failures", [])):
        raise ValueError("Invalid quality LOD UV publication evidence")
    if result["ready"] != response["exported"]:
        raise ValueError("Inconsistent quality LOD publication envelope")
    if response["exported"]:
        if (response.get("path") != path or response["bytes_written"] == 0
                or not result["pipeline"]["accepted"]
                or result.get("export_check") is None or result["export_check"].get("ok") is not True
                or result.get("export_fidelity") is None
                or result["export_fidelity"].get("passed") is not True):
            raise ValueError("Invalid quality LOD written-file envelope")
    elif response.get("path") is not None or response["bytes_written"] != 0:
        raise ValueError("Invalid quality LOD rejected-file envelope")
    return response


def verify_quality_lod_export(client, path, options, *, expected_revision, texture_files=None):
    """Ask Rust to rederive the candidate and check an existing GLB read-only.

    This certifies correspondence to the current source/options/explicit inputs,
    not historical provenance or visual appearance. Python performs no file IO,
    geometry evaluation, retries or automatic resubmission.
    """
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64 - 1:
        raise ValueError("expected_revision must be a u64 Python integer")
    if type(path) is not str or not path:
        raise ValueError("path must be a nonempty string")
    if type(options) is not dict:
        raise ValueError("options must be a native quality LOD export dictionary")
    payload = {"command": "verify_quality_lod_export", "path": path,
               "expected_revision": expected_revision, "options": options}
    if texture_files is not None:
        if (type(texture_files) is not dict
                or any(type(uri) is not str or not uri or type(local) is not str or not local
                       for uri, local in texture_files.items())):
            raise ValueError("texture_files must map nonempty URI strings to local path strings")
        payload["texture_files"] = texture_files
    request = _bounded_json(payload)
    requested_uv = _bounded_json(request["options"].get("uv_quality"))
    response = client.call(request)
    if (type(response) is not dict or response.get("backend") != "cpu-asset-derivation"
            or type(response.get("revision")) is not int
            or response["revision"] != expected_revision
            or type(response.get("document_id")) is not str or not response["document_id"]
            or response.get("document_changed") is not False
            or response.get("read_only") is not True
            or type(response.get("verified")) is not bool or response.get("path") != path
            or type(response.get("bytes_read")) is not int
            or not 0 <= response["bytes_read"] <= 2**64 - 1):
        raise ValueError("Invalid quality LOD verification envelope")
    result = response.get("result")
    if (type(result) is not dict or type(result.get("verified")) is not bool
            or type(result.get("pipeline")) is not dict
            or type(result["pipeline"].get("accepted")) is not bool
            or type(result.get("export_failures")) is not list
            or "export_check" not in result or "export_fidelity" not in result):
        raise ValueError("Invalid quality LOD verification result")
    for name, flag in (("export_check", "ok"), ("export_fidelity", "passed")):
        report = result[name]
        if report is not None and (type(report) is not dict or type(report.get(flag)) is not bool):
            raise ValueError("Invalid quality LOD verification report")
    uv_passed = _uv_quality_passed(result, requested_uv)
    passed = (uv_passed and result["pipeline"]["accepted"]
              and result["export_check"] is not None and result["export_check"]["ok"]
              and result["export_fidelity"] is not None and result["export_fidelity"]["passed"]
              and not result["export_failures"])
    if result["verified"] != response["verified"] or response["verified"] != passed:
        raise ValueError("Inconsistent quality LOD verification envelope")
    if response["verified"] and response["bytes_read"] == 0:
        raise ValueError("Invalid quality LOD verified-file envelope")
    if not result["pipeline"]["accepted"] and (result["export_check"] is not None
                                               or result["export_fidelity"] is not None):
        raise ValueError("Invalid quality LOD rejected-pipeline reports")
    return response
