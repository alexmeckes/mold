"""Bounded ordinary-session edit trials and retained revision review. See advice.md."""
from copy import deepcopy
import sys
from uuid import uuid4

from .mesh_kernel import KernelError
from .mesh_revision_compare import compare_revisions

__all__ = ["assess_surfaces", "probe_bevel", "probe_parameters", "explain_failure", "review_changes"]

_MAX_TRIALS = 32
_MAX_F32 = float.fromhex("0x1.fffffep127")
_REJECTIONS = {
    "invalid_geometry", "unsupported_operation", "program_failed", "geometric_intersection",
    "goal_failed", "invalid_input", "unsupported_topology", "no_free_vertices",
    "no_free_influence", "bound_exceeded", "non_convergence", "objective_not_improved",
    "legacy_invalid", "legacy_unsupported", "intersection", "preflight_unsupported",
}


def explain_failure(error):
    """Keep the native diagnostic, following program/part wrappers to the cause."""
    response = error.response if isinstance(error, KernelError) else error
    if not isinstance(response, dict) or response.get("ok") is not False:
        raise ValueError("expected a KernelError or failed JSONL response")
    diagnostic = response.get("diagnostic")
    cause = diagnostic or {}
    while isinstance(cause.get("cause"), dict):
        cause = cause["cause"]
    code = cause.get("code", "unknown")
    condition = cause.get("condition") or cause.get("message") or ""
    operation = cause.get("operation")
    kind = operation.get("kind") if isinstance(operation, dict) else None
    suggestion = cause.get("remedy") or "Inspect the request schema and current document before retrying."
    if code == "program_failed" and condition.startswith("target mismatch"):
        suggestion = ("Resolve the named target again and compare candidate_count with the "
                      "intended kind and count. Correct the selection without widening the bounds.")
    elif code == "unsupported_operation" and condition.startswith("bevel width must be less"):
        suggestion = "Test smaller authorized widths on the same edge and inspect its incident faces."
    elif code in {"unsupported_operation", "invalid_geometry"} and kind == "bevel":
        suggestion = "Inspect the edge neighborhood and represented width. Preserve precision and contact guards."
    elif code == "invalid_geometry" and kind == "inset":
        suggestion = "Inspect the selected face boundary and holes. Test a smaller inset if allowed."
    elif code == "bound_exceeded":
        suggestion = "Compare observed and required values. Revise the edit within the original bound."
    elif code in {"no_free_vertices", "no_free_influence"}:
        suggestion = "Inspect the selected patch and pinned vertices for available interior controls."
    elif code == "stale_revision":
        suggestion = "Refresh document identity and revision, then resolve targets and prepare anew."
    elif code == "request_conflict":
        suggestion = "Check the original receipt. Use a fresh request ID only for a distinct edit."
    elif code == "execution_failure":
        suggestion = "Inspect the reported backend and reason before retrying on the intended executor."
    return {"code": code, "condition": condition, "suggestion": suggestion,
            "diagnostic": deepcopy(diagnostic), "error": response.get("error")}


def _target(target, kind):
    if isinstance(target, dict) and target.get("entity_kind") == kind:
        lo, hi = target.get("min_count"), target.get("max_count")
        if type(lo) is int and type(hi) is int and 1 <= lo <= hi <= 100000:
            if kind == "face" or hi == 1:
                return
    raise ValueError(f"expected a count-checked {kind} target (exactly one for bevel)")


def _trials(client, candidates, expected_document_id, expected_revision, goals, *, program=False):
    if (type(expected_revision) is not int or not 0 <= expected_revision < 2**64
            or type(expected_document_id) is not str or not expected_document_id):
        raise ValueError("expected an ordinary document ID and u64 revision")
    candidates, goals = deepcopy((candidates, list(goals)))
    # Pin the inspect and every prepare under Client's send lock. A replacement
    # may reuse the same revision. Discard our own token even after interference.
    generation = None

    def guard():
        nonlocal generation
        if generation is not None and generation != client._send_generation:
            raise RuntimeError("stale trial after an intervening client request")
        generation = client._send_generation + 1

    status = client._call({"command": "inspect", "detail": "compact"}, on_send=guard)
    if status["document_id"] != expected_document_id or status["revision"] != expected_revision:
        raise ValueError("stale document identity or revision")
    if program and status["program"] is None:
        raise ValueError("parameter trials require an active program")
    if not program and status["program"] is not None:
        raise ValueError("active program requires program edits, not direct target trials")
    trials = []
    for label, command in candidates:
        commands = [command]
        if goals:
            commands.append({"command": "check_goals", "goals": goals})
        request = {"command": "prepare", "commands": commands, "detail": "compact",
                   "expected_revision": expected_revision, "request_id": str(uuid4())}
        try:
            result = client._call(request, on_send=guard)
        except KernelError as error:
            failure = explain_failure(error)
            if failure["code"] not in _REJECTIONS:
                raise
            trials.append({"candidate": label, "accepted": False, "failure": failure})
        else:
            try:
                trials.append({"candidate": label, "accepted": True,
                               "difference": result["difference"]})
            finally:
                client.call({"command": "discard", "token": result["token"]})
                generation += 1
    if generation != client._send_generation:
        raise RuntimeError("stale trial after an intervening client request")
    return {"document_id": expected_document_id, "revision": expected_revision, "trials": trials}


def probe_parameters(client, alternatives, *, expected_document_id, expected_revision, goals=()):
    """Evaluate labeled, atomic control changes against the same native program."""
    if not isinstance(alternatives, dict) or not 1 <= len(alternatives) <= _MAX_TRIALS:
        raise ValueError("supply 1..32 named alternatives")
    candidates = []
    for label, values in alternatives.items():
        if not isinstance(label, str) or not label or not isinstance(values, dict) or not values:
            raise ValueError("each alternative needs a label and parameter mapping")
        for name, value in values.items():
            if (not isinstance(name, str) or not name or type(value) not in (int, float)
                    or not -sys.float_info.max <= value <= sys.float_info.max or float(value) != value):
                raise ValueError("parameters need names and finite, lossless f64 values")
        candidates.append((label, {"command": "set_parameters", "values": values}))
    return _trials(client, candidates, expected_document_id, expected_revision, goals, program=True)


def _target_edit(target, operation):
    return {"command": "apply_to_target", "target": target, "operation": operation}


def assess_surfaces(client, targets, edit, *, expected_document_id, expected_revision, goals=()):
    """Try one selection operation independently on each labeled face target."""
    if not isinstance(targets, dict) or not 1 <= len(targets) <= _MAX_TRIALS:
        raise ValueError("supply 1..32 labeled face targets")
    for name, target in targets.items():
        if type(name) is not str or not name:
            raise ValueError("each surface needs a nonempty name")
        _target(target, "face")
    report = _trials(client, [(name, _target_edit(target, edit)) for name, target in targets.items()],
                     expected_document_id, expected_revision, goals)
    report["accepted_surfaces"] = [t["candidate"] for t in report["trials"] if t["accepted"]]
    return report


def probe_bevel(client, target, widths, *, expected_document_id, expected_revision, goals=(),
                refine_steps=0):
    """Test supplied widths and optionally narrow a witnessed pass/fail interval."""
    _target(target, "edge")
    if (type(widths) not in (list, tuple) or not 1 <= len(widths) <= _MAX_TRIALS
            or any(type(w) not in (int, float) or not 0 < w <= _MAX_F32 for w in widths)):
        raise ValueError("supply 1..32 positive finite widths within the ordinary f32 range")
    if type(refine_steps) is not int or not 0 <= refine_steps <= _MAX_TRIALS - len(widths):
        raise ValueError("refinement and explicit widths must fit the 32-trial budget")
    goals = list(goals)
    candidates = [(w, _target_edit(target, {"kind": "bevel", "width": w})) for w in widths]
    report = _trials(client, candidates, expected_document_id, expected_revision, goals)
    low = max(
        (t["candidate"] for t in report["trials"] if t["accepted"]), default=None)
    high = min((t["candidate"] for t in report["trials"]
                if low is not None and not t["accepted"] and t["candidate"] > low), default=None)
    if high is not None:
        for _ in range(refine_steps):
            width = (low + high) / 2
            if not low < width < high:
                break
            command = _target_edit(target, {"kind": "bevel", "width": width})
            step = _trials(client, [(width, command)], expected_document_id, expected_revision, goals)
            trial, = step["trials"]
            report["trials"].append(trial)
            if trial["accepted"]:
                low = width
            else:
                high = width
    report["largest_accepted_width"] = low
    report["next_rejected_width"] = high
    return report


def review_changes(before, after, *, expected, binary, reference=False, max_changes=32):
    """Compare exact expected changed paths against all three retained diff domains."""
    domains = ("program", "dimension_target", "mesh")
    if type(expected) is not list or len(expected) > 3 * 4096:
        raise ValueError("expected must be a list of domain-prefixed changed paths")
    remaining = {}
    for path in expected:
        if (type(path) is not list or not path or path[0] not in domains
                or any(type(p) is not str and not (type(p) is int and p >= 0) for p in path)
                or tuple(path) in remaining):
            raise ValueError("expected unique paths starting with program, dimension_target or mesh")
        remaining[tuple(path)] = path
    comparison = compare_revisions(before, after, binary=binary, reference=reference,
                                   max_changes=max_changes)
    unexpected = []
    incomplete = []
    for domain in domains:
        section = comparison[domain]
        if section["truncated"] or any(c.get("path_omitted") for c in section["changes"]):
            incomplete.append(domain)
        for change in section["changes"]:
            if "path" in change:
                path = [domain, *change["path"]]
                if remaining.pop(tuple(path), None) is None:
                    unexpected.append(path)
    stale = [side for side in ("before", "after")
             if (stamp := comparison[side]["dimension_target_stamp"])["present"]
             and not stamp["current"]]
    missing = [path for path in remaining.values() if path[0] not in incomplete]
    return {"paths_match": not (unexpected or missing or incomplete), "unexpected": unexpected,
            "missing": missing, "incomplete_domains": incomplete, "stale_targets": stale,
            "comparison": comparison}
