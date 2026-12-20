"""Explicit exact attribute audits; see attribute-preservation.md."""
import copy
from .mesh_quality import _bounded_json

__all__ = ["assess_attribute_preservation", "require_attribute_preservation"]

_SCOPE = "Exact protected source vertex positions, distinct incident UV0/UV1/RGBA/material/shading classes, protected edge segments, seam/crease metadata and distinct edge-side classes using persistent vertex IDs. Incident multiplicities and numeric edge/face IDs may change. No appearance, interpolation, deformation, analytic continuity or topological equivalence certification."


def _require(condition):
    if not condition:
        raise ValueError("Invalid or contradictory attribute preservation evidence")


def _uint(value, maximum=2**64-1):
    _require(type(value) is int and 0 <= value <= maximum)
    return value


def _bits(value, length):
    _require(type(value) is list and len(value) == length)
    for item in value:
        _uint(item, 2**32-1)


def _label(value):
    _require(type(value) is dict)
    _uint(value.get("material"), 2**32-1)
    _require(type(value.get("smooth_shading")) is bool)


def _class(value):
    _label(value)
    _bits(value.get("uv0_bits"), 2)
    for key, length in (("uv1_bits", 2), ("color_bits", 4)):
        _require(key in value)
        if value[key] is not None:
            _bits(value[key], length)


def _difference(witness, stem, count_stem, validator, changed):
    missing, extra = witness.get("missing_"+stem), witness.get("extra_"+stem)
    _require("missing_"+stem in witness and "extra_"+stem in witness)
    for value in (missing, extra):
        if value is not None:
            validator(value)
    _require(changed == (missing is not None or extra is not None))
    if count_stem:
        source = _uint(witness.get("source_"+count_stem+"_count"), 8192*64)
        candidate = _uint(witness.get("candidate_"+count_stem+"_count"), 8192*64)
        _require(not (missing is not None and source == 0))
        _require(not (extra is not None and candidate == 0))
        _require(changed or source == candidate)


def _report(report, options, reference):
    _require(type(report) is dict and report.get("scope") == _SCOPE)
    _require(report.get("options") == options and type(report["options"].get("hotspot_limit")) is int)
    for field in ("protected_vertices", "protected_edges", "failed_vertices", "failed_edges", "total_failures"):
        _uint(report.get(field), 2**32-1)
    _require(report["failed_vertices"] <= report["protected_vertices"] <= min(16384, len(reference["vertices"])))
    _require(report["failed_edges"] <= report["protected_edges"] <= min(24576, len(reference["edges"])))
    globals_expected = []
    for flag, reason, stem, validator in (
        ("channel_availability_exact", "channel_availability_changed", "channel_availability", _availability),
        ("material_shading_labels_exact", "material_shading_labels_changed", "material_shading_label", _label),
    ):
        _require(type(report.get(flag)) is bool)
        if not report[flag]:
            globals_expected.append(reason)
        _difference(report, stem, None, validator, not report[flag])
    _require(report.get("global_failures") == globals_expected)
    total = report["failed_vertices"] + report["failed_edges"] + len(globals_expected)
    _require(report["total_failures"] == total)
    _require(type(report.get("passed")) is bool and report["passed"] == (total == 0))
    for kind in ("vertex", "edge"):
        hotspots = report.get(kind+"_hotspots")
        failures = report["failed_vertices" if kind == "vertex" else "failed_edges"]
        _require(type(hotspots) is list and len(hotspots) == min(failures, options["hotspot_limit"]))
        seen = set()
        for witness in hotspots:
            _require(type(witness) is dict)
            identity = _uint(witness.get("source_"+kind))
            _require(identity not in seen)
            seen.add(identity)
            reasons = witness.get("reasons")
            allowed = ({"missing_vertex", "position_changed", "corner_classes_changed"} if kind == "vertex" else
                       {"missing_edge", "endpoint_positions_changed", "seam_changed", "crease_changed", "edge_side_classes_changed"})
            _require(type(reasons) is list and bool(reasons) and all(type(r) is str and r in allowed for r in reasons))
            _require(len(set(reasons)) == len(reasons))
            if kind == "vertex":
                _bits(witness.get("source_position_bits"), 3)
                _require("candidate_position_bits" in witness)
                candidate = witness["candidate_position_bits"]
                if candidate is not None:
                    _bits(candidate, 3)
                _require(("missing_vertex" in reasons) == (candidate is None))
                _require(("position_changed" in reasons) == (candidate is not None and candidate != witness["source_position_bits"]))
                _difference(witness, "class", "class", _class, "corner_classes_changed" in reasons)
            else:
                _bits_ids(witness.get("source_vertices"))
                protection = witness.get("protection")
                keys = {"boundary", "seam", "crease", "corner_or_material_or_shading_discontinuity"}
                _require(type(protection) is dict and protection.keys() == keys and all(type(v) is bool for v in protection.values()) and any(protection.values()))
                candidate = witness.get("candidate_edge")
                if candidate is not None:
                    _uint(candidate)
                _require("candidate_edge" in witness and ("missing_edge" in reasons) == (candidate is None))
                _require(type(witness.get("source_seam")) is bool)
                _uint(witness.get("source_crease_bits"), 2**32-1)
                for key in ("candidate_seam", "candidate_crease_bits"):
                    _require(key in witness and (witness[key] is None) == (candidate is None))
                if candidate is not None:
                    _require(type(witness["candidate_seam"]) is bool)
                    _uint(witness["candidate_crease_bits"], 2**32-1)
                _require(("seam_changed" in reasons) == (candidate is not None and witness["candidate_seam"] != witness["source_seam"]))
                _require(("crease_changed" in reasons) == (candidate is not None and witness["candidate_crease_bits"] != witness["source_crease_bits"]))
                _difference(witness, "side", "side", _side, "edge_side_classes_changed" in reasons)


def _bits_ids(value):
    _require(type(value) is list and len(value) == 2)
    for item in value:
        _uint(item)
    _require(value[0] < value[1])


def _side(value):
    _require(type(value) is list and len(value) == 2)
    for item in value:
        _class(item)


def _availability(value):
    _require(type(value) is dict and value.keys() == {"uv1", "color"} and all(type(v) is bool for v in value.values()))


def assess_attribute_preservation(client, reference, *, expected_revision, candidate=None, options=None, token=None):
    """Return copied exact audit evidence; reject malformed evidence without retries."""
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64-1:
        raise ValueError("expected_revision must be a u64 Python integer")
    if token is not None and (type(token) is not str or not token):
        raise ValueError("token must be a nonempty prepared candidate token")
    if token is not None and candidate is not None:
        raise ValueError("candidate and token are mutually exclusive")
    if type(reference) is not dict or (candidate is not None and type(candidate) is not dict):
        raise ValueError("reference and candidate must be ordinary PolyMesh dictionaries")
    if options is not None and (type(options) is not dict or options.keys() - {"hotspot_limit"}):
        raise ValueError("Unsupported attribute preservation options")
    resolved = {"hotspot_limit": 16, **(options or {})}
    if type(resolved["hotspot_limit"]) is not int or not 1 <= resolved["hotspot_limit"] <= 64:
        raise ValueError("hotspot_limit must be an integer in 1..64")
    request = {"command": "inspect_attribute_preservation", "expected_revision": expected_revision,
               "reference": reference, "options": resolved}
    if candidate is not None:
        request["candidate"] = candidate
    if token is not None:
        request["token"] = token
    request = _bounded_json(request)
    for mesh in (request["reference"], request.get("candidate", request["reference"])):
        if (type(mesh.get("vertices")) is not dict or not mesh["vertices"]
                or type(mesh.get("faces")) is not dict or not mesh["faces"]
                or type(mesh.get("edges")) is not dict):
            raise ValueError("Attribute preservation requires nonempty mesh evidence")
    inspection = _bounded_json(client.call(copy.deepcopy(request)))
    scope = "prepared" if token is not None else ("provided" if candidate is not None else "current_document")
    _require(type(inspection) is dict and inspection.get("candidate_scope") == scope)
    _require(inspection.get("token") == token)
    _require(type(inspection.get("revision")) is int and inspection["revision"] == expected_revision)
    _require(type(inspection.get("document_id")) is str and bool(inspection["document_id"]))
    _require(inspection.get("executor") == "cpu_diagnostic" and inspection.get("read_only") is True and inspection.get("published") is False)
    _report(inspection.get("report"), resolved, request["reference"])
    passed = inspection["report"]["passed"]
    return {"passed": passed, "status": "pass" if passed else "fail", "scope": _SCOPE,
            "reference": request["reference"], "candidate": request.get("candidate"),
            "candidate_scope": scope, "token": token, "options": copy.deepcopy(resolved),
            "expected_revision": expected_revision, "inspection": inspection}


def require_attribute_preservation(client, reference, *, expected_revision, candidate=None, options=None, token=None):
    """Return passing assessment or raise ValueError carrying ``assessment``."""
    assessment = assess_attribute_preservation(client, reference, expected_revision=expected_revision,
                                               candidate=candidate, options=options, token=token)
    if not assessment["passed"]:
        error = ValueError("Attribute preservation audit failed")
        error.assessment = assessment
        raise error
    return assessment
