"""Guarded local edits to named steps of an ordinary native construction program.

For indexed positions, prefer doc.surface().vertices(..., count=..., remember=...)
or mesh.edit_files with a count-checked list of moves. See edit-files.md.

No native checkpoint JSON is rewritten. The kernel regenerates one replacement
program against its retained base, validates it and publishes atomically.
"""
import argparse
import copy
from decimal import Decimal
import json
import math
from pathlib import Path
import sys
import uuid

from .mesh_kernel import Client, MAX_REQUEST_BYTES
from .mesh_output import output_stage, publish_pair, save_full_history, verify_reopen, program_digest
from .mesh_delivery import _hash
from .mesh_program import ProgramDocument
from .mesh_export_checks import _section_verification_checks
from .mesh_parameter_guard import add_dimension_arguments
from .mesh_dimension_policy import recorded_drawing_changes, prepare_dimension_policy, read_saved_dimension_target


MAX_PATCHES = 128
MAX_PATH_DEPTH = 32
MAX_JSON_DEPTH = 64


def _json(value):
    """Bounded, iterative validation; cycles/deep Python input cannot recurse."""
    pending = [(value, 0)]
    nodes = 0
    while pending:
        item, depth = pending.pop()
        nodes += 1
        if depth > MAX_JSON_DEPTH or nodes > MAX_REQUEST_BYTES:
            raise ValueError("Patch JSON exceeds depth/node limits")
        if item is None or type(item) in (str, bool, int):
            continue
        if type(item) is float and math.isfinite(item):
            continue
        if type(item) is list:
            children = item
        elif type(item) is dict and all(type(key) is str for key in item):
            children = item.values()
        else:
            raise ValueError("Patch values must be finite JSON values with string object keys")
        if len(children) > MAX_REQUEST_BYTES:
            raise ValueError("Patch JSON exceeds node limits")
        pending.extend((child, depth + 1) for child in children)


def _equal(a, b):
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(_equal(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(_equal(x, y) for x, y in zip(a, b))
    if type(a) is float and a == 0.0 and b == 0.0:
        return math.copysign(1.0, a) == math.copysign(1.0, b)
    return a == b


def _retained_replacement(original, value):
    """Anticipate exact integer literals in fields already retained as f64.

    Other JSON types stay authored. Reject loss before sending a verified edit.
    """
    if type(original) is float and type(value) is int:
        try:
            converted = float(value)
        except OverflowError:
            raise ValueError("Verified replacement is not an exactly representable f64") from None
        if not math.isfinite(converted) or converted != value:
            raise ValueError("Verified replacement is not an exactly representable f64")
        return converted
    if type(original) is list and type(value) is list:
        return [_retained_replacement(original[i], item) if i < len(original) else item
                for i, item in enumerate(value)]
    if type(original) is dict and type(value) is dict:
        return {key: _retained_replacement(original[key], item) if key in original else item
                for key, item in value.items()}
    return value


def _parent(step, path):
    current = step
    for key in path[:-1]:
        current = _get(current, key)
    _get(current, path[-1])  # Require an existing final field; no insertion.
    return current, path[-1]


def _get(value, key):
    if type(value) is dict and type(key) is str and key in value:
        return value[key]
    if type(value) is list and type(key) is int and 0 <= key < len(value):
        return value[key]
    raise ValueError("Patch path does not address an existing field with the correct key/index type")


def _select_paths(value, path, prefix=()):
    """None traverses array members only; missing branches simply do not match."""
    if not path:
        yield list(prefix), value
        return
    key, *tail = path
    if key is None:
        if type(value) is list:
            for index, child in enumerate(value):
                yield from _select_paths(child, tail, prefix + (index,))
    else:
        try:
            child = _get(value, key)
        except ValueError:
            return
        yield from _select_paths(child, tail, prefix + (key,))


class ProgramSourceDocument(ProgramDocument):
    """Borrow a single idle Client. Ordinary programs only; precise stacks are separate."""
    def inspect_source(self):
        """Compact discovery without decoding checkpoint envelopes or mesh payloads."""
        source = self.client.inspect()
        program = source.get("program")
        if not isinstance(program, dict) or not isinstance(program.get("steps"), list):
            raise ValueError("An active ordinary native construction program is required")
        return copy.deepcopy({"document_id": source.get("document_id"),
                              "revision": source.get("revision"),
                              "parameters": program.get("parameters", {}),
                              "steps": [{"name": s["name"], "kind": s["action"]["kind"]}
                                        for s in program["steps"]]})

    def inspect_steps(self, name=None, *, snapshot=None):
        source = self.client.inspect() if snapshot is None else snapshot
        program = source.get("program")
        if not isinstance(program, dict) or not isinstance(program.get("steps"), list):
            raise ValueError("An active ordinary native construction program is required")
        steps = program["steps"]
        if name is not None:
            matches = [s for s in steps if s.get("name") == name]
            if len(matches) != 1:
                raise ValueError("Step name must identify exactly one top-level step")
            return copy.deepcopy(matches[0])
        return [{"name": s["name"], "kind": s["action"]["kind"]} for s in steps]

    def edit_step(self, step, path, *, expected, value, goals=(), verify=False):
        return self.edit_steps([dict(step=step, path=path, expected=expected, value=value)], goals=goals, verify=verify)

    def edit_steps(self, patches, *, goals=(), verify=False):
        """Replace existing action fields, checking every expectation on one original.

        Paths are arrays of string object keys and integer array indices rooted at
        ["action", ...]. With count, None traverses arrays and exact expected
        matches must equal that positive count. Expectations use exact JSON
        types and values (1 != 1.0).
        All changes are one native replace_program, with optional final goals.
        """
        self.last_edit_evidence = None
        generation = []
        source = self.client._call({"command": "inspect"}, on_send=lambda:
                                  generation.append(self.client._send_generation + 1))
        revision = source.get("revision")
        original = source.get("program")
        if (type(revision) is not int or not 0 <= revision < 2**64
                or not isinstance(original, dict) or not isinstance(original.get("steps"), list)):
            raise ValueError("An active ordinary native construction program snapshot is required")
        # Bound the whole iterable before any pairwise overlap checks.
        bounded = []
        for patch in patches:
            if len(bounded) >= MAX_PATCHES:
                raise ValueError("At most 128 field patches are accepted")
            bounded.append(patch)
        _json(bounded)
        if len(json.dumps(bounded, allow_nan=False, ensure_ascii=False).encode("utf-8")) + 1 > MAX_REQUEST_BYTES:
            raise ValueError("Patch JSON exceeds 1 MiB")
        expanded = []
        for patch in bounded:
            if type(patch) is dict and "count" in patch:
                if (set(patch) != {"step", "path", "expected", "value", "count"}
                        or type(patch["step"]) is not str
                        or type(patch["count"]) is not int or not 1 <= patch["count"] <= MAX_PATCHES
                        or type(patch["path"]) is not list
                        or not 2 <= len(patch["path"]) <= MAX_PATH_DEPTH
                        or patch["path"][0] != "action"
                        or any(k is not None and type(k) not in (str, int) for k in patch["path"])):
                    raise ValueError("Counted selectors require step, bounded action path, expected, value and count 1..128")
                matches = [s for s in original["steps"] if s.get("name") == patch["step"]]
                if len(matches) != 1:
                    raise ValueError("Step name must identify exactly one top-level step")
                selected = []
                for path, current in _select_paths(matches[0], patch["path"]):
                    if _equal(current, patch["expected"]):
                        selected.append(dict(step=patch["step"], path=path,
                                             expected=patch["expected"], value=patch["value"]))
                        if len(selected) + len(expanded) > MAX_PATCHES:
                            raise ValueError("At most 128 expanded field patches are accepted")
                if len(selected) != patch["count"]:
                    raise ValueError("Selector count mismatch: expected " + str(patch["count"]) + ", found " + str(len(selected)))
                expanded.extend(selected)
            else:
                expanded.append(patch)
            if len(expanded) > MAX_PATCHES:
                raise ValueError("At most 128 expanded field patches are accepted")
        bounded = expanded
        definition = copy.deepcopy(original)
        updates = []
        addressed = []
        for patch in bounded:
            if (type(patch) is not dict or set(patch) != {"step", "path", "expected", "value"}
                    or type(patch["step"]) is not str):
                raise ValueError("Each patch requires step, path, expected and value")
            path = patch["path"]
            if (type(path) is not list or not 2 <= len(path) <= MAX_PATH_DEPTH or path[0] != "action"
                    or any(type(k) not in (str, int) for k in path)):
                raise ValueError('Path requires 2..32 elements ["action", ...] with string keys/integer indices')
            _json(patch["expected"])
            _json(patch["value"])
            matches = [i for i, step in enumerate(original["steps"]) if step.get("name") == patch["step"]]
            if len(matches) != 1:
                raise ValueError("Step name must identify exactly one top-level step")
            index = matches[0]
            for other_index, other_path in addressed:
                n = min(len(path), len(other_path))
                if index == other_index and path[:n] == other_path[:n]:
                    raise ValueError("Patch paths must not overlap")
            addressed.append((index, path.copy()))
            parent, key = _parent(original["steps"][index], path)
            if not _equal(parent[key], patch["expected"]):
                raise ValueError("Original value mismatch for step " + patch["step"] + " at " + repr(path))
            updates.append((index, path.copy(), copy.deepcopy(patch["value"])))
        if not updates:
            raise ValueError("At least one guarded field patch is required")
        for index, path, value in updates:
            parent, key = _parent(definition["steps"][index], path)
            parent[key] = _retained_replacement(parent[key], value) if verify else value
        commands = [{"command": "replace_program", "program": definition}]
        goals = copy.deepcopy(list(goals))
        if goals:
            commands.append({"command": "check_goals", "goals": goals})

        def guard():
            if self.client._send_generation != generation[0]:
                raise RuntimeError("Program source snapshot is stale after an intervening client request")

        result = self.client._call({"command": "apply", "request_id": str(uuid.uuid4()),
                                    "expected_revision": revision, "commands": commands}, on_send=guard)
        if verify:
            after = self.client.inspect()
            intended = program_digest(definition)
            if program_digest(after.get("program")) != intended:
                raise ValueError("Native edit did not retain the intended patched program")
            if after["document_id"] != source["document_id"] or after["revision"] != revision + 1:
                raise ValueError("Native edit changed guarded document identity or revision")
            self.last_edit_evidence = {
                "document_id": source["document_id"], "input_revision": revision,
                "output_revision": after["revision"],
                "before_program_sha256": program_digest(original),
                "after_program_sha256": intended,
                "program_digest_scope": "inspected_program_definition",
                "changes": copy.deepcopy(bounded),
                "unchanged_retained_program_fields": True,
            }
        return result


def _read(path):
    if path == "-":
        stream = getattr(sys.stdin, "buffer", sys.stdin)
        text = stream.read(MAX_REQUEST_BYTES)
    else:
        with Path(path).open("rb") as stream:
            text = stream.read(MAX_REQUEST_BYTES)
    raw = text.encode("utf-8") if isinstance(text, str) else text
    if len(raw) + 1 > MAX_REQUEST_BYTES:
        raise ValueError("Patch JSON exceeds 1 MiB")
    text = raw.decode("utf-8")
    # Guard nesting before json.loads, including on interpreters with low recursion limits.
    depth = 0
    quoted = escaped = False
    for char in text:
        if quoted:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                quoted = False
        elif char == '"':
            quoted = True
        elif char in "[{":
            depth += 1
            if depth > MAX_JSON_DEPTH:
                raise ValueError("Patch JSON exceeds depth limit 64")
        elif char in "]}":
            depth -= 1
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("Duplicate JSON key: " + key)
            result[key] = value
        return result
    def finite_float(literal):
        value = float(literal)
        if value == 0.0 and Decimal(literal) != 0:
            raise ValueError("Nonzero JSON float underflows f64")
        return value
    result = json.loads(text, object_pairs_hook=unique, parse_float=finite_float)
    _json(result)
    return result


def _transform_domain_evidence(domain, selected_count, total_coordinates):
    """Recognize the normalized single-transform evidence from the cage editor."""
    fields = {'step', 'group', 'where', 'count', 'matrix',
              'original_local_indices', 'selection_scope'}
    if (set(domain) != fields or type(domain['count']) is not int or
            domain['count'] != selected_count or
            domain['selection_scope'] != 'original_resolved_authored_f64_positions' or
            type(total_coordinates) is not int or total_coordinates % 3):
        return False
    matrix = domain['matrix']
    if (type(matrix) is not list or len(matrix) != 3 or
            any(type(row) is not list or len(row) != 4 for row in matrix)):
        return False
    if any(type(value) is not float or not math.isfinite(value)
           for row in matrix for value in row):
        return False
    indices = domain['original_local_indices']
    return (type(indices) is list and len(indices) == selected_count and
            all(type(index) is int and 0 <= index < total_coordinates // 3
                for index in indices) and len(set(indices)) == len(indices))


def patch_source(source, patches, *, binary, out=".", reference=False, verify=False,
                 receipt=False, checks=None, export_checks=None,
                 dimension_policy=None, use_saved_target=False, target_values=None,
                 expected_source_sha256=None, _indexed_region_selection=None, _check_revised=None):
    """Guard native source fields and publish a validated ordinary delivery.

    Patches and optional check specifications are in-memory JSON values. Return
    the CLI delivery report; failures raise and publish no new delivery files.
    verify independently reopens native source and delivers that process's OBJ.
    """
    if type(patches) is not list:
        raise ValueError("Patches must contain a JSON array")
    # Private evidence channel for the frozen cage selector. Keep its dedicated
    # shape separate from delivery fields; it cannot override publisher results.
    if _indexed_region_selection is not None:
        _json(_indexed_region_selection)
        evidence_fields = set(_indexed_region_selection) if type(_indexed_region_selection) is dict else set()
        single = {'selected_vertex_count', 'target_domain'}
        batch = {'selected_vertex_count', 'target_domains', 'changed_coordinate_count',
                 'unchanged_coordinate_count', 'total_coordinate_count'}
        required = batch if 'target_domains' in evidence_fields else single
        if (not required <= evidence_fields <= required | {'convex_certificates'} or
                type(_indexed_region_selection['selected_vertex_count']) is not int or
                _indexed_region_selection['selected_vertex_count'] < 1):
            raise ValueError('Invalid indexed region selection evidence')
        if required == single:
            valid = type(_indexed_region_selection['target_domain']) is dict
        else:
            domains = _indexed_region_selection['target_domains']
            changed = _indexed_region_selection['changed_coordinate_count']
            minimum_changed = _indexed_region_selection['selected_vertex_count']
            if (type(domains) is list and all(type(domain) is dict for domain in domains)
                    and any('matrix' in domain for domain in domains)):
                if (len(domains) != 1 or not _transform_domain_evidence(
                        domains[0], minimum_changed,
                        _indexed_region_selection['total_coordinate_count'])):
                    raise ValueError('Invalid indexed transform selection evidence')
                # A transform can leave selected points on its fixed axis.
                minimum_changed = 1
            valid = (type(domains) is list and 1 <= len(domains) <= 64 and
                     all(type(domain) is dict for domain in domains) and
                     type(changed) is int and changed >= minimum_changed and
                     type(_indexed_region_selection['unchanged_coordinate_count']) is int and
                     _indexed_region_selection['unchanged_coordinate_count'] >= 0 and
                     type(_indexed_region_selection['total_coordinate_count']) is int and
                     changed + _indexed_region_selection['unchanged_coordinate_count'] ==
                     _indexed_region_selection['total_coordinate_count'])
        if not valid:
            raise ValueError('Invalid indexed region selection evidence')
        _indexed_region_selection = copy.deepcopy(_indexed_region_selection)
    source_path = Path(source).resolve(strict=True)
    source_hash = _hash(source_path)
    if expected_source_sha256 is not None and source_hash != expected_source_sha256:
        raise ValueError("Source changed since the guarded source audit")
    with Client(binary, reference=reference) as client:
        document = ProgramSourceDocument(client)
        before = document.load(source_path)
        target, checks, export_checks = prepare_dimension_policy(
            client, before, dimension_policy=dimension_policy, use_saved_target=use_saved_target,
            target_values=target_values, checks=checks, export_checks=export_checks)
        drawing_changes = None
        if target is not None and receipt and verify:
            drawing_changes = recorded_drawing_changes(client, before, target)
        if _hash(source_path) != source_hash:
            raise ValueError("Source changed while loading")
        document.edit_steps(patches, verify=verify or receipt)
        evidence = document.last_edit_evidence
        if _hash(source_path) != source_hash:
            raise ValueError("Source changed while editing")
        needs_snapshot = checks is not None or export_checks is not None or _check_revised is not None
        snapshot = document.inspect() if needs_snapshot else None
        if _check_revised is not None:
            _check_revised(before, snapshot)
        checked = None
        if checks is not None:
            from .mesh_measure import measure
            checked = measure(client, checks, snapshot=snapshot, metres_per_model_unit=1.0)
        with output_stage(out) as (directory, stage):
            native, obj = stage/"revised-native.mesh.json", stage/"revised.obj"
            saved = save_full_history(document, native, dimension_target=target,
                                      expected_revision=snapshot['revision'] if target is not None else None)
            document.export_obj(obj)
            changes = evidence["changes"] if evidence is not None else patches
            changed = [p for p in changes if not _equal(
                p["expected"], _retained_replacement(p["expected"], p["value"])
                if evidence is not None else p["value"])]
            report = {"changed_step_count": len({p["step"] for p in changed}),
                      "changed_field_count": sum(p.get("count", 1) for p in changed), "document_id": saved["document_id"],
                      "revision": saved["revision"],
                      "checkpoint_encoding": saved.get("encoding", "pretty_json"),
                      "history_policy": "full",
                      "paths": {"native": str(directory/native.name), "obj": str(directory/obj.name)}}
            if _indexed_region_selection is not None:
                report['selected_vertex_count'] = _indexed_region_selection['selected_vertex_count']
                for field in ('target_domain', 'target_domains', 'changed_coordinate_count',
                              'unchanged_coordinate_count', 'total_coordinate_count'):
                    if field in _indexed_region_selection:
                        report[field] = _indexed_region_selection[field]
            if verify:
                report["verification"] = verify_reopen(
                    client, native, obj, saved=saved, staged_export=True,
                    expected_program_sha256=evidence["after_program_sha256"],
                    expected_dimension_target=target)
            if evidence is not None:
                report["edit_receipt"] = dict(evidence, source_sha256=source_hash)
                if drawing_changes is not None:
                    report["edit_receipt"]["drawing_changes"] = drawing_changes
                if (_indexed_region_selection is not None and
                        'convex_certificates' in _indexed_region_selection):
                    report['edit_receipt']['convex_certificates'] = _indexed_region_selection['convex_certificates']
            if checked is not None:
                report["checks"] = checked
            if verify and receipt:
                export_checks = _section_verification_checks(export_checks, target)
            if export_checks is not None:
                from .mesh_export_checks import check_export
                report["export_checks"] = check_export(obj, export_checks, mesh=snapshot["mesh"], scale=1.0)
            extras = []
            if receipt:
                receipt_path = stage / "revised-receipt.json"
                report["paths"]["receipt"] = str(directory / receipt_path.name)
                report["delivery_receipt"] = {
                    "schema": "mesh_source_edit_delivery_v1",
                    "expected_filenames": {k: Path(v).name for k, v in report["paths"].items()},
                    "sha256": {"native": _hash(native), "obj": _hash(obj)},
                }
                receipt_path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
                extras.append(receipt_path)
            if _hash(source_path) != source_hash:
                raise ValueError("Source changed before publication")
            json.dumps(report, allow_nan=False)
            publish_pair(directory, native, obj, *extras)
        return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("inspect", "patch"):
        p = sub.add_parser(name)
        p.add_argument("--binary", type=Path, default=Path("target/release/mesh-cli"))
        p.add_argument("--reference", action="store_true")
        p.add_argument("--source", type=Path, required=True)
        if name == "inspect":
            p.add_argument("--step")
            p.add_argument("--dimension-target", action="store_true",
                           help="Read saved independent dimensions and their revision")
        else:
            p.add_argument("--patch", required=True, help="JSON patch-list file, or - for stdin")
            p.add_argument("--out", type=Path, default=Path("."))
            p.add_argument("--verify-reopen", action="store_true")
            p.add_argument("--receipt", action="store_true", help="Publish revised-receipt.json last")
            p.add_argument("--checks", type=Path, help="Physical measurement checks JSON")
            p.add_argument("--export-checks", type=Path, help="Independent OBJ checks JSON")
            add_dimension_arguments(p, edit=True)
    args = parser.parse_args(argv)
    try:
        patches = _read(args.patch) if args.command == "patch" else None
        if patches is not None and type(patches) is not list:
            raise ValueError("Patch file must contain a JSON array")
        if args.command == "patch":
            if args.dimension_policy is not None or args.target or args.retain_target or args.use_saved_target:
                from .mesh_measure import dimension_cli_options
                policy = dimension_cli_options(args)
            else:
                policy = {'checks': _read(args.checks) if args.checks else None,
                          'export_checks': _read(args.export_checks) if args.export_checks else None}
            report = patch_source(
                args.source, patches, binary=args.binary, out=args.out,
                reference=args.reference, verify=args.verify_reopen, receipt=args.receipt,
                **policy)
        else:
            with Client(args.binary, reference=args.reference) as client:
                document = ProgramSourceDocument(client)
                source_path = args.source.resolve(strict=True)
                source_hash = _hash(source_path)
                snapshot = document.load(source_path)
                if _hash(source_path) != source_hash:
                    raise ValueError("Source changed while loading")
                report = document.inspect_source() if args.step is None else {"step": document.inspect_steps(args.step)}
                if args.dimension_target:
                    report['dimension_target'] = read_saved_dimension_target(client, snapshot, require_current=False)
        print(json.dumps(report, allow_nan=False))
        return 0
    except Exception as error:
        print(json.dumps({"ok": False, "error_type": type(error).__name__, "error": str(error)}), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
